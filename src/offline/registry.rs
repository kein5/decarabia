mod recovery;
pub use recovery::repair;

use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io,
};

pub(super) fn regular(path: &Path) -> Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(format!("reparse point: {}", path.display()).into());
        }
    }
    if meta.is_symlink() {
        return Err(format!("unexpected link: {}", path.display()).into());
    }
    Ok(meta.is_file())
}

// Walk components under a private, user-controlled root before opening a file.
pub(super) fn directory(root: &Path, path: &Path, create: bool) -> Result<()> {
    let mut dir = root.to_owned();
    for component in path.strip_prefix(root)?.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err("invalid directory".into());
        }
        dir.push(component);
        if create
            && let Err(e) = fs::create_dir(&dir)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        if regular(&dir)? || !dir.is_dir() {
            return Err(format!("expected directory: {}", dir.display()).into());
        }
    }
    Ok(())
}

fn require_file(root: &Path, path: &Path) -> Result<()> {
    directory(root, path.parent().unwrap(), false)?;
    if !regular(path)? {
        return Err(format!("expected regular file: {}", path.display()).into());
    }
    Ok(())
}

pub(super) fn open(root: &Path, path: &Path) -> Result<File> {
    require_file(root, path)?;
    Ok(File::open(path)?)
}
fn create(root: &Path, path: &Path) -> Result<File> {
    directory(root, path.parent().unwrap(), true)?;
    Ok(File::create_new(path)?)
}

pub(super) fn open_lock(root: &Path, name: &str) -> Result<File> {
    let dir = root.join("locks");
    directory(root, &dir, true)?;
    open_or_create_regular(&dir.join(name))
}

pub(super) fn open_or_create_regular(path: &Path) -> Result<File> {
    match File::create_new(path) {
        Ok(file) => Ok(file),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if !regular(path)? {
                return Err(format!("expected regular file: {}", path.display()).into());
            }
            Ok(File::options().read(true).write(true).open(path)?)
        }
        Err(e) => Err(e.into()),
    }
}

/// An error opening or initializing the store, independent of the CLI operation.
#[derive(Debug)]
pub struct DatabaseError {
    path: PathBuf,
    cause: Box<dyn Error>,
}

impl std::fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let io = self.cause.downcast_ref::<io::Error>();
        let reason = match io {
            Some(e) if e.kind() == io::ErrorKind::PermissionDenied => "access denied",
            #[cfg(windows)]
            Some(e) if e.raw_os_error() == Some(206) => "path too long, shorten DECARABIA_HOME",
            _ => "open or initialization failed",
        };
        write!(
            f,
            "store database {}: {reason}: {}",
            self.path.display(),
            self.cause
        )
    }
}

impl Error for DatabaseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.cause.as_ref())
    }
}

fn database_error(root: &Path, cause: impl Into<Box<dyn Error>>) -> Box<dyn Error> {
    Box::new(DatabaseError {
        path: store::database_path(root),
        cause: cause.into(),
    })
}

pub(super) fn connect(root: &Path) -> Result<Connection> {
    initialize(root).map_err(|e| database_error(root, e))
}

pub(super) fn connect_existing(root: &Path, read_only: bool) -> Result<Connection> {
    match fs::symlink_metadata(store::database_path(root)) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err("no store database".into()),
        Err(e) => return Err(database_error(root, e)),
    }
    if !read_only {
        return connect(root);
    }
    let invalid = |e| database_error(root, e);
    validate_database_paths(root).map_err(invalid)?;
    open_database(root, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(invalid)
}

pub(super) fn read_transaction<'a>(
    root: &Path,
    conn: &'a mut Connection,
) -> Result<rusqlite::Transaction<'a>> {
    let sql_error = |e| database_error(root, e);
    let tx = conn.transaction().map_err(sql_error)?;
    let version = user_version(&tx).map_err(sql_error)?;
    check_version(version).map_err(|e| database_error(root, e))?;
    Ok(tx)
}

#[cfg(not(windows))]
fn open_database(root: &Path, flags: OpenFlags) -> Result<Connection> {
    let path = store::database_path(root);
    Ok(Connection::open_with_flags(path, flags)?)
}

#[cfg(windows)]
fn open_database(root: &Path, flags: OpenFlags) -> Result<Connection> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};

    // canonicalize an existing directory to obtain an extended-length path
    // even on hosts where the system long-path policy is disabled.
    let root = root.canonicalize()?;
    let db = store::database_path(&root);
    if root
        .join("db.sqlite3-journal")
        .as_os_str()
        .encode_wide()
        .count()
        >= 32767
    {
        return Err("database journal path too long, shorten DECARABIA_HOME".into());
    }
    match Connection::open_with_flags_and_vfs(&db, flags, "win32-longpath") {
        Ok(conn) => Ok(conn),
        Err(error) => {
            // SQLite collapses several OS errors into CANTOPEN. Ask Windows
            // for the corresponding rights without creating a probe file.
            if error.sqlite_error_code() == Some(rusqlite::ErrorCode::CannotOpen) {
                if flags.contains(OpenFlags::SQLITE_OPEN_READ_ONLY) {
                    File::open(db)?;
                } else if db.try_exists()? {
                    File::options().read(true).write(true).open(db)?;
                } else {
                    const FILE_ADD_FILE: u32 = 2;
                    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x02000000;
                    File::options()
                        .access_mode(FILE_ADD_FILE)
                        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                        .open(root)?;
                }
            }
            Err(error.into())
        }
    }
}

fn user_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
}

fn check_version(version: i64) -> Result<()> {
    // Stores created before versioning use SQLite's default user_version.
    if version != 0 {
        return Err(format!("unsupported store database version {version}").into());
    }
    Ok(())
}

fn validate_database_paths(root: &Path) -> Result<bool> {
    regular(root)?;
    let mut has_database = false;
    for name in [
        "db.sqlite3",
        "db.sqlite3-journal",
        "db.sqlite3-wal",
        "db.sqlite3-shm",
    ] {
        let path = root.join(name);
        match fs::symlink_metadata(&path) {
            Ok(_) if !regular(&path)? => {
                return Err(format!("invalid database file: {}", path.display()).into());
            }
            Ok(meta) if name == "db.sqlite3" => has_database = meta.len() > 0,
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(has_database)
}

fn initialize(root: &Path) -> Result<Connection> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        // Extended paths still have a per-component limit on NTFS.
        // Windows can report a generic invalid name for an overlong component.
        for part in root.components() {
            if let std::path::Component::Normal(name) = part
                && name.encode_wide().count() > 255
            {
                return Err("path component too long, shorten each folder name in DECARABIA_HOME to 255 UTF-16 units or fewer".into());
            }
        }
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(root)?;
    let has_database = validate_database_paths(root)?;
    if !has_database {
        for name in ["views", "trash", "staging", "terms", "blobs"] {
            let path = root.join(name);
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
                Ok(_) => directory(root, &path, false)?,
            }
            if fs::read_dir(&path)?.next().transpose()?.is_some() {
                return Err(format!(
                    "database missing or empty while {name} contains data. Restore the matching store backup before retrying."
                ).into());
            }
        }
    }
    let mut conn = open_database(root, OpenFlags::default())?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_version(user_version(&tx)?)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS unknown_approvals(generation TEXT,package TEXT,scope TEXT,lock_hash TEXT,actor TEXT,approved_at INTEGER);
 CREATE TABLE IF NOT EXISTS metadata(generation TEXT,package TEXT,kind TEXT,value TEXT,source TEXT,PRIMARY KEY(generation,package,kind,value,source));
 CREATE INDEX IF NOT EXISTS by_tag ON metadata(kind,value);
 CREATE TABLE IF NOT EXISTS user_tags(package TEXT,value TEXT,PRIMARY KEY(package,value));
 CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY,state TEXT,reserved INTEGER,generation TEXT);
 CREATE TABLE IF NOT EXISTS reviews(job TEXT,actor TEXT,unknown_terms INTEGER,approved_at INTEGER);
 CREATE TABLE IF NOT EXISTS targets(job TEXT,package TEXT,previous TEXT,PRIMARY KEY(job,package));
 CREATE TABLE IF NOT EXISTS checkpoints(job TEXT,source TEXT,size INTEGER,digest TEXT,n INTEGER,etag TEXT,PRIMARY KEY(job,source));
 CREATE TABLE IF NOT EXISTS garbage(kind TEXT,name TEXT,PRIMARY KEY(kind,name));
 CREATE TABLE IF NOT EXISTS owners(project TEXT,root TEXT,package TEXT,generation TEXT,PRIMARY KEY(project,root,package));
 CREATE TABLE IF NOT EXISTS pins(
             package TEXT, version TEXT, digest TEXT NOT NULL, PRIMARY KEY(package,version));
         CREATE TABLE IF NOT EXISTS generations(
             generation TEXT PRIMARY KEY, lock_text TEXT NOT NULL, lock_hash TEXT NOT NULL,
             accepted_by TEXT, installed_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS packages(
             generation TEXT, package TEXT, version TEXT, variant TEXT,
             PRIMARY KEY(generation,package));
         CREATE TABLE IF NOT EXISTS files(
             generation TEXT, package TEXT, path TEXT, size INTEGER, digest TEXT,
             PRIMARY KEY(generation,package,path));
         CREATE TABLE IF NOT EXISTS current(
             package TEXT PRIMARY KEY,generation TEXT NOT NULL);",
    )?;
    tx.execute_batch("INSERT INTO owners SELECT 'legacy',package,package,generation FROM current c WHERE NOT EXISTS(SELECT 1 FROM owners o WHERE o.package=c.package AND o.generation=c.generation);")?;
    tx.commit()?;
    Ok(conn)
}

fn check(root: &Path, path: &Path, file: &Artifact) -> Result<()> {
    if !file.digest.verify_artifact(open(root, path)?, file.size)? {
        return Err(Box::new(Mismatch(path.to_owned())));
    }
    Ok(())
}

pub(super) fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn materialize(root: &Path, job: &Path, source: &Path, file: &Artifact) -> Result<()> {
    let blob = store::blob_path(root, &file.digest);
    directory(root, blob.parent().unwrap(), true)?;
    if blob.try_exists()? {
        check(root, &blob, file)?;
    } else {
        let input = source.join(&file.import_dir).join(file.path.to_string());
        let part = stage_blob(root, job, source, &input, file)?;
        fs::rename(part, &blob)?;
        sync_directory(blob.parent().unwrap())?;
    }
    copy_view_file(root, job, file)
}

fn stage_blob(
    root: &Path,
    job: &Path,
    source: &Path,
    input: &Path,
    file: &Artifact,
) -> Result<PathBuf> {
    let part = job.join(format!("{}.part", file.digest));
    let mut staging = create(root, &part)?;
    let source_file = open(source, input).map_err(|e| format!("{}: {e}", input.display()))?;
    if !store::stage_import(source_file, &mut staging, file.size, &file.digest)? {
        return Err(Box::new(Mismatch(input.to_owned())));
    }
    Ok(part)
}

fn copy_view_file(root: &Path, job: &Path, file: &Artifact) -> Result<()> {
    let blob = store::blob_path(root, &file.digest);
    let dest = job
        .join("view")
        .join(file.package.to_string())
        .join(file.path.to_string());
    let mut copy = create(root, &dest)?;
    if !clone::copy(open(root, &blob)?, &mut copy, file)? {
        return Err(Box::new(Mismatch(dest)));
    }
    Ok(())
}

fn ensure_absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(_) => Err(format!("refusing to overwrite {}", path.display()).into()),
    }
}

fn publish_view(root: &Path, job: &Path, generation: &str, files: &[Artifact]) -> Result<()> {
    // Flush the nested directory entries as well as the file contents.
    let mut dirs = std::collections::BTreeSet::new();
    for file in files {
        let dest = job
            .join("view")
            .join(file.package.to_string())
            .join(file.path.to_string());
        dirs.extend(
            dest.ancestors()
                .skip(1)
                .take_while(|p| *p != job)
                .map(Path::to_owned),
        );
    }
    for dir in dirs.iter().rev() {
        sync_directory(dir)?;
    }
    let views = root.join("views");
    directory(root, &views, true)?;
    let dest = views.join(generation);
    ensure_absent(&dest)?;
    fs::rename(job.join("view"), dest)?;
    sync_directory(&views)?;
    sync_directory(root)?;
    Ok(())
}

fn check_space(root: &Path, plan: &Plan, reserved: u64) -> Result<()> {
    let files = plan.files.iter().map(|f| (&f.digest, f.size));
    let mut verified = std::collections::HashSet::new();
    // Avoid an extra pass over large blobs when even an empty store fits.
    if crate::capacity::estimate(files.clone(), &verified)?.fits(space::available(root)?, reserved)
    {
        return Ok(());
    }
    for file in &plan.files {
        let path = store::blob_path(root, &file.digest);
        if !verified.contains(&file.digest) && path.try_exists()? {
            check(root, &path, file)?;
            verified.insert(file.digest.clone());
        }
    }
    let estimate = crate::capacity::estimate(files, &verified)?;
    let free = space::available(root)?;
    if !estimate.fits(free, reserved) {
        return Err(format!(
            "NO_SPACE: need {} bytes, {free} available at {}. Free space and retry import.",
            estimate.required,
            root.display()
        )
        .into());
    }
    Ok(())
}

pub(super) fn publish(plan: &Plan, source: &Path) -> Result<String> {
    let root = store::root()?;
    publish_at(root.clone(), plan, source).map_err(|error| {
        if disk_full(error.as_ref()) {
            format!(
                "NO_SPACE: {error} at {}. Free space and retry import.",
                root.display()
            )
            .into()
        } else {
            error
        }
    })
}

pub(super) fn disk_full(error: &(dyn Error + 'static)) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|e| e.kind() == io::ErrorKind::StorageFull)
        || error
            .downcast_ref::<rusqlite::Error>()
            .is_some_and(|e| e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull))
        || error.source().is_some_and(disk_full)
}

pub(super) fn publish_at(root: PathBuf, plan: &Plan, source: &Path) -> Result<String> {
    let mut conn = connect(&root)?;
    if conn.is_readonly("main")? {
        return Err(format!(
            "read-only store database: check write access to {}",
            root.display()
        )
        .into());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut pins = crate::catalog::ManifestPins::default();
    for (id, version, digest) in &plan.pins {
        let key = [id.to_string(), version.to_string()];
        let previous: Option<String> = tx
            .query_row(
                "SELECT digest FROM pins WHERE package=? AND version=?",
                params![key[0], key[1]],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(old) = previous {
            pins.record(id.clone(), version.clone(), old.parse()?)?;
        }
        pins.record(id.clone(), version.clone(), digest.clone())?;
        tx.execute(
            "INSERT OR IGNORE INTO pins VALUES(?,?,?)",
            params![key[0], key[1], digest.to_string()],
        )?;
    }
    if let Some(id) = &plan.job {
        let conflict:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM targets LEFT JOIN current USING(package) WHERE job=? AND previous IS NOT current.generation)",[id],|r|r.get(0))?;
        if conflict {
            return Err("registration changed: replan required".into());
        }
    }
    let reserved: i64 = tx.query_row(
        "SELECT coalesce(sum(reserved),0) FROM jobs WHERE id IS NOT ?",
        [&plan.job],
        |r| r.get(0),
    )?;
    check_space(&root, plan, reserved.try_into()?)?;
    let generation: String = if let Some(job) = &plan.job {
        tx.query_row(
            "SELECT generation FROM jobs WHERE id=? AND state='materializing'",
            [job],
            |r| r.get(0),
        )?
    } else {
        tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?
    };
    if generation.len() != 32 || !generation.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid generation".into());
    }
    let job = root.join("staging").join(&generation);
    directory(&root, job.parent().unwrap(), true)?;
    fs::create_dir(&job)?;
    // Readers only see registrations after commit. A crash after rename can
    // leave an unregistered directory, never a partially registered generation.
    let result = (|| -> Result<()> {
        for (digest, body) in &plan.texts {
            let path = store::terms_path(&root, digest);
            directory(&root, path.parent().unwrap(), true)?;
            if !path.try_exists()? {
                let tmp = job.join("terms");
                let mut out = create(&root, &tmp)?;
                out.write_all(body.as_bytes())?;
                out.sync_all()?;
                drop(out);

                fs::rename(tmp, &path)?;
            }
            let mut bytes = vec![];
            std::io::Read::read_to_end(&mut open(&root, &path)?, &mut bytes)?;
            if Sha256Digest::from_bytes(&bytes) != *digest {
                return Err(Box::new(Mismatch(path)));
            }
        }
        for file in &plan.files {
            materialize(&root, &job, source, file)?;
            tx.execute(
                "INSERT INTO files VALUES(?,?,?,?,?)",
                params![
                    generation,
                    file.package.to_string(),
                    file.path.to_string(),
                    i64::try_from(file.size.get())?,
                    file.digest.to_string()
                ],
            )?;
        }
        publish_view(&root, &job, &generation, &plan.files)?;
        let accepted = plan.required().first().map(|key| &key.user);
        tx.execute(
            "INSERT INTO generations VALUES(?,?,?,?,unixepoch())",
            params![generation, plan.lock, plan.hash(), accepted],
        )?;
        for key in &plan.terms {
            if key.terms.expression == crate::draft::UNKNOWN {
                tx.execute(
                    "INSERT INTO unknown_approvals VALUES(?,?,?,?,?,unixepoch())",
                    params![
                        generation,
                        key.package.to_string(),
                        format!("{:?}", key.scope),
                        plan.hash(),
                        key.user
                    ],
                )?;
            }
            if key.scope != terms::Scope::Package {
                continue;
            }
            let package = key.package.to_string();
            tx.execute(
                "INSERT INTO packages VALUES(?,?,?,?)",
                params![
                    generation,
                    package,
                    key.version.to_string(),
                    key.variant.to_string()
                ],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO current VALUES(?,?)",
                params![package, generation],
            )?;
        }
        lifecycle::register(&tx, plan, &generation)?;
        tags::index(&tx, &generation, &plan.tags)?;
        if let Some(id) = &plan.job
            && tx.execute("UPDATE jobs SET state='installed',reserved=0,generation=? WHERE id=? AND state='materializing'",params![generation,id])?!=1{return Err("inactive job".into())}
        tx.commit()?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(job);
    result?;
    Ok(generation)
}

/// List the latest registered generation of each package.
pub fn list() -> Result<String> {
    let conn = connect(&store::root()?)?;
    let mut stmt = conn.prepare(
        "SELECT package,version,variant,generation FROM current
         JOIN packages USING(package,generation) ORDER BY package",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(format!(
            "{} {} {} {}",
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.join("\n"))
}
fn current(conn: &Connection, id: &PackageId) -> Result<String> {
    let generation: String = conn.query_row(
        "SELECT generation FROM current WHERE package=?",
        [id.to_string()],
        |r| r.get(0),
    )?;
    if generation.len() != 32 || !generation.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid generation".into());
    }
    Ok(generation)
}

/// Return the package directory inside its most recent generation.
pub fn path(package: &str) -> Result<String> {
    let id: PackageId = package.parse()?;
    let root = store::root()?;
    let generation = current(&connect(&root)?, &id)?;
    let dir = root.join("views").join(generation).join(package);
    directory(&root, &dir, false)?;
    Ok(dir
        .into_os_string()
        .into_string()
        .map_err(|_| "non-UTF-8 path")?)
}

/// Check the entire generation, including dependencies and CAS originals.
pub fn verify(package: &str) -> Result<String> {
    let root = store::root()?;
    let conn = connect(&root)?;
    let generation = current(&conn, &package.parse()?)?;
    verify_generation(&root, &conn, &generation)
}

type FileIndex = BTreeMap<(PackageId, RelativeFile), (NonZeroU64, Sha256Digest)>;

fn locked_terms(table: &Table) -> Option<BTreeSet<Sha256Digest>> {
    let mut digests = BTreeSet::new();
    for package in table.get("packages")?.as_array()? {
        let artifacts = package.get("variant")?.get("artifacts")?.as_array()?;
        let licenses = std::iter::once(package.get("license")?)
            .chain(artifacts.iter().filter_map(|file| file.get("license")));
        for license in licenses {
            digests.insert(license.get("text_sha256")?.as_str()?.parse().ok()?);
        }
    }
    Some(digests)
}

fn check_terms(root: &Path, digest: &Sha256Digest) -> Result<()> {
    let path = store::terms_path(root, digest);
    let file = open(root, &path)?;
    // Terms have no pinned length. Bound the read to the observed size
    // and authenticate the complete nonempty text against the lock.
    let size = NonZeroU64::new(file.metadata()?.len()).ok_or("empty license text")?;
    if !digest.verify_artifact(file, size)? {
        return Err(Box::new(Mismatch(path)));
    }
    Ok(())
}

fn locked_files(table: &Table) -> Option<FileIndex> {
    let mut files = FileIndex::new();
    for package in table.get("packages")?.as_array()? {
        let id: PackageId = package.get("id")?.as_str()?.parse().ok()?;
        let artifacts = package.get("variant")?.get("artifacts")?.as_array()?;
        if artifacts.is_empty() {
            return None;
        }
        for artifact in artifacts {
            let path = artifact.get("path")?.as_str()?.parse().ok()?;
            let size = NonZeroU64::new(artifact.get("size")?.as_integer()?.try_into().ok()?)?;
            let digest = artifact.get("sha256")?.as_str()?.parse().ok()?;
            if files.insert((id.clone(), path), (size, digest)).is_some() {
                return None;
            }
        }
    }
    (!files.is_empty()).then_some(files)
}

pub(super) fn verify_generation(
    root: &Path,
    conn: &Connection,
    generation: &str,
) -> Result<String> {
    let (count, _) = verify_rows(conn, generation, Verification::Generation(root))?;
    Ok(format!("verified {count} files in {generation}"))
}

pub(super) fn verify_file_index(conn: &Connection, generation: &str) -> Result<()> {
    verify_rows(conn, generation, Verification::Index).map(|_| ())
}

pub(super) fn require_current_view(root: &Path, conn: &Connection, generation: &str) -> Result<()> {
    verify_rows(conn, generation, Verification::Presence(root))
        .map(|_| ())
        .map_err(|e| format!("cannot collect: current view {generation}: {e}").into())
}

pub(super) fn verify_view(root: &Path, conn: &Connection, generation: &str) -> Result<()> {
    verify_rows(conn, generation, Verification::View(root)).map(|_| ())
}

enum Verification<'a> {
    Index,
    Presence(&'a Path),
    View(&'a Path),
    Generation(&'a Path),
}

fn verify_rows(
    conn: &Connection,
    generation: &str,
    mode: Verification<'_>,
) -> Result<(usize, Table)> {
    let (lock, hash): (String, String) = conn.query_row(
        "SELECT lock_text, lock_hash FROM generations WHERE generation=?",
        [generation],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut errors = vec![];
    let intact = Sha256Digest::from_bytes(lock.as_bytes()).to_string() == hash;
    let table = if intact {
        let table = parse_lock(&lock).ok();
        if let Verification::Generation(root) = mode {
            if let Some(digests) = table.as_ref().and_then(locked_terms) {
                for digest in digests {
                    if let Err(e) = check_terms(root, &digest) {
                        errors.push(format!("terms {digest}: {e}"));
                    }
                }
            } else {
                errors.push("invalid terms in stored lock".to_owned());
            }
        }
        table
    } else {
        errors.push("stored lock digest mismatch".to_owned());
        None
    };
    let mut expected = table.as_ref().and_then(locked_files);
    let mut stmt = conn.prepare(
        "SELECT package,path,size,digest FROM files WHERE generation=? ORDER BY package,path",
    )?;
    let mut rows = stmt.query([&generation])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let file = Artifact {
            package: row.get::<_, String>(0)?.parse()?,
            path: row.get::<_, String>(1)?.parse()?,
            size: NonZeroU64::try_from(u64::try_from(row.get::<_, i64>(2)?)?)?,
            digest: row.get::<_, String>(3)?.parse()?,
            import_dir: String::new(),
        };
        let view = |root: &Path| store::view_path(root, generation, &file.package, &file.path);
        let result = match mode {
            Verification::Index => Ok(()),
            Verification::Presence(root) => require_file(root, &view(root)?),
            Verification::View(root) | Verification::Generation(root) => {
                check(root, &view(root)?, &file)
            }
        };
        if let Err(e) = result {
            errors.push(format!("view {}/{}: {e}", file.package, file.path));
        }
        if let Verification::Generation(root) = mode
            && let Err(e) = check(root, &store::blob_path(root, &file.digest), &file)
        {
            errors.push(format!("blob {}/{}: {e}", file.package, file.path));
        }
        if let Some(index) = &mut expected
            && index.remove(&(file.package, file.path)) != Some((file.size, file.digest))
        {
            expected = None;
        }
        count += 1;
    }
    if count == 0 {
        errors.push("empty generation".to_owned());
    }
    if intact && !expected.is_some_and(|index| index.is_empty()) {
        errors.push("file index mismatch".to_owned());
    }
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    Ok((count, table.ok_or("invalid stored lock")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_store_version_stops_before_initialization() -> Result<()> {
        let root = std::env::temp_dir().join(format!("deca-version-{}", std::process::id()));
        fs::create_dir(&root)?;
        let path = store::database_path(&root);
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA user_version = 42;")?;
        drop(db);
        let result = connect(&root);
        let db = Connection::open(&path)?;
        let objects: i64 = db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        drop(db);
        let error = result.err().map(|e| e.to_string()).unwrap_or_default();
        fs::remove_dir_all(root)?;
        assert_eq!((objects, version), (0, 42));
        assert!(
            error.contains("unsupported store database version 42"),
            "{error}"
        );
        Ok(())
    }
}
