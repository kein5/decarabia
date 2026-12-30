use super::*;
use std::collections::HashSet;

use crate::capacity::EstimateError;
use crate::integrity::CopyStatus;
use crate::repair::{BlobAction, plan};

#[derive(Default)]
struct Recovery<'a> {
    replacements: Vec<Replacement<'a>>,
    missing: Vec<String>,
    rebuild: bool,
}

struct Replacement<'a> {
    file: &'a Artifact,
    source: Option<PathBuf>,
    quarantine: bool,
}

fn plan_repairs<'a>(
    root: &Path,
    db: &Connection,
    generation: &str,
    files: &'a [Artifact],
) -> Result<Recovery<'a>> {
    let mut by_digest: BTreeMap<&'a Sha256Digest, Vec<&'a Artifact>> = BTreeMap::new();
    for file in files {
        by_digest.entry(&file.digest).or_default().push(file);
    }
    let mut recovery = Recovery::default();
    for (digest, copies) in by_digest {
        let file = copies[0];
        if copies.iter().any(|f| f.size != file.size) {
            return Err(EstimateError::ConflictingSizes.into());
        }
        let blob = status(root, &store::blob_path(root, digest), file)?;
        let mut paths = copies
            .iter()
            .map(|f| store::view_path(root, generation, &f.package, &f.path))
            .collect::<io::Result<Vec<_>>>()?;
        let mut views = paths
            .iter()
            .map(|path| status(root, path, file))
            .collect::<Result<Vec<_>>>()?;
        if blob != CopyStatus::Verified
            && !views.contains(&CopyStatus::Verified)
            && let Some(path) = verified_donor(root, db, generation, file)?
        {
            views.push(CopyStatus::Verified);
            paths.push(path);
        }
        let plan = plan(digest, blob, &views, true)?;
        recovery.rebuild |= !plan.rebuild_views.is_empty();
        let source = match plan.blob {
            BlobAction::Keep => continue,
            BlobAction::CopyView(index) => Some(paths[index].clone()),
            BlobAction::MissingOffline(digest) => {
                recovery.missing.push(digest.to_string());
                None
            }
            BlobAction::FetchPinned => return Err("offline repair planned a download".into()),
        };
        recovery.replacements.push(Replacement {
            file,
            source,
            quarantine: plan.quarantine_blob,
        });
    }
    Ok(recovery)
}

fn status(root: &Path, path: &Path, file: &Artifact) -> Result<CopyStatus> {
    let handle = match open(root, path) {
        Ok(handle) => handle,
        Err(e)
            if e.downcast_ref::<io::Error>().map(io::Error::kind)
                == Some(io::ErrorKind::NotFound) =>
        {
            return Ok(CopyStatus::Missing);
        }
        Err(e) => return Err(e),
    };
    match file.digest.copy_status(file.size, Ok(handle)) {
        CopyStatus::Unreadable(kind) => {
            Err(format!("cannot read {}: {kind}", path.display()).into())
        }
        found => Ok(found),
    }
}

fn verified_donor(
    root: &Path,
    db: &Connection,
    generation: &str,
    file: &Artifact,
) -> Result<Option<PathBuf>> {
    let mut stmt = db.prepare(
        "SELECT f.generation,f.package,f.path,t.name IS NOT NULL
         FROM files f JOIN generations g USING(generation)
         LEFT JOIN garbage t ON t.kind='view' AND t.name=f.generation
         WHERE f.digest=? AND f.size=? AND (f.generation<>? OR t.name IS NOT NULL)
         ORDER BY EXISTS(SELECT 1 FROM owners o WHERE o.generation=g.generation) DESC,
                  g.rowid DESC,f.package,f.path",
    )?;
    let size = i64::try_from(file.size.get())?;
    let mut rows = stmt.query(params![file.digest.to_string(), size, generation])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        if !lifecycle::valid_generation(&name) {
            return Err(format!("invalid generation {name:?}").into());
        }
        let package: PackageId = row.get::<_, String>(1)?.parse()?;
        let path: RelativeFile = row.get::<_, String>(2)?.parse()?;
        let candidate = store::view_path(root, &name, &package, &path)?;
        if name != generation && status(root, &candidate, file)? == CopyStatus::Verified {
            return Ok(Some(candidate));
        }
        if row.get::<_, bool>(3)? {
            let relative = candidate.strip_prefix(root.join("views").join(&name))?;
            let pending = root
                .join("trash")
                .join(format!("view-{name}"))
                .join(relative);
            if status(root, &pending, file)? == CopyStatus::Verified {
                return Ok(Some(pending));
            }
        }
    }
    let pending: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM garbage WHERE kind='blob' AND name=?)",
        [file.digest.to_string()],
        |r| r.get(0),
    )?;
    if pending {
        let candidate = root.join("trash").join(format!("blob-{}", file.digest));
        if status(root, &candidate, file)? == CopyStatus::Verified {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

type Failure = (u8, String);

fn storage(error: Box<dyn Error>) -> Failure {
    if disk_full(error.as_ref()) {
        (
            4,
            format!("NO_SPACE: {error}. Free space and retry repair."),
        )
    } else if error.is::<Mismatch>() || error.is::<EstimateError>() {
        (5, error.to_string())
    } else {
        (4, error.to_string())
    }
}

/// Restore the registered generation from verified local copies without fetching
/// or renewing consent. A damaged view is replaced by a separate generation.
pub fn repair(package: &str) -> std::result::Result<String, Failure> {
    let id = package
        .parse::<PackageId>()
        .map_err(|e| (2, e.to_string()))?;
    let root = store::root().map_err(|e| (2, e.to_string()))?;
    let mut db = repair_database(&root).map_err(storage)?;
    let guard = open_lock(&root, "gc").map_err(storage)?;
    guard
        .try_lock()
        .map_err(|e| (4, format!("cannot lock store for repair: {e}")))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| storage(e.into()))?;
    check_version(user_version(&tx).map_err(|e| storage(e.into()))?).map_err(storage)?;
    let generation =
        current(&tx, &id).map_err(|e| (2, format!("no current generation for {id}: {e}")))?;
    if lifecycle::active_job(&tx).map_err(|e| storage(e.into()))? {
        return Err((4, "active job: postpone repair".into()));
    }
    let files = pinned_files(&root, &tx, &generation, package)
        .map_err(|e| (5, format!("cannot repair {generation}: {e}")))?;
    let plan = plan_repairs(&root, &tx, &generation, &files).map_err(storage)?;
    if !plan.rebuild && plan.replacements.is_empty() {
        return Ok(format!("verified {} files in {generation}", files.len()));
    }
    let next: String = tx
        .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(|e| storage(e.into()))?;
    let notice = if plan.replacements.iter().any(|r| r.quarantine) {
        "; damaged blobs preserved in trash/quarantine"
    } else {
        ""
    };
    if !plan.missing.is_empty() {
        for replacement in &plan.replacements {
            if replacement.quarantine {
                quarantine(&root, &next, replacement.file).map_err(storage)?;
            }
        }
        return Err((
            5,
            format!(
                "MISSING_OFFLINE {}: no verified local copy for {generation}{notice}",
                plan.missing.join(", ")
            ),
        ));
    }
    plan.check_space(&root, &tx, &files).map_err(storage)?;
    let staging = root.join("staging");
    directory(&root, &staging, true).map_err(storage)?;
    let job = staging.join(&next);
    fs::create_dir(&job).map_err(|e| storage(e.into()))?;
    let result = (|| -> Result<String> {
        plan.restore_blobs(&root, &job, &next)?;
        let target = if plan.rebuild {
            for file in &files {
                copy_view_file(&root, &job, file)?;
            }
            replace_registration_preserving_priority(&tx, &generation, &next)?;
            publish_view(&root, &job, &next, &files)?;
            &next
        } else {
            &generation
        };
        verify_generation(&root, &tx, target)?;
        tx.commit()?;
        Ok(format!(
            "repaired {generation}: restored {} blobs, current view {target}{notice}",
            plan.replacements.len()
        ))
    })();
    let _ = fs::remove_dir_all(job);
    result.map_err(storage)
}

fn repair_database(root: &Path) -> Result<Connection> {
    if !validate_database_paths(root)? {
        return Err("no store database".into());
    }
    let db = open_database(root, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    if db.is_readonly("main")? {
        return Err("read-only store database".into());
    }
    Ok(db)
}

fn pinned_files(
    root: &Path,
    db: &Connection,
    generation: &str,
    package: &str,
) -> Result<Vec<Artifact>> {
    let (_, table) = verify_rows(db, generation, Verification::Index)?;
    for digest in locked_terms(&table).ok_or("invalid terms in stored lock")? {
        check_terms(root, &digest).map_err(|e| format!("terms {digest}: {e}"))?;
    }
    if !lifecycle::registrations_consistent(db, Some(generation))? {
        return Err("inconsistent package registration".into());
    }
    let packages = table
        .get("packages")
        .and_then(toml::Value::as_array)
        .ok_or("missing packages")?;
    let count: i64 = db.query_row(
        "SELECT count(*) FROM packages WHERE generation=?",
        [generation],
        |r| r.get(0),
    )?;
    if count != i64::try_from(packages.len())? {
        return Err("package index mismatch".into());
    }
    let mut seen = BTreeSet::new();
    for node in packages {
        let package_table = node.as_table().ok_or("invalid locked package")?;
        let name = field(package_table, "id")?;
        let variant = node
            .get("variant")
            .and_then(toml::Value::as_table)
            .ok_or("missing variant")?;
        let pinned: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM packages JOIN pins USING(package,version)
             WHERE generation=? AND package=? AND version=? AND variant=? AND digest=?)",
            params![
                generation,
                name,
                field(package_table, "version")?,
                field(variant, "id")?,
                field(package_table, "manifest_sha256")?
            ],
            |r| r.get(0),
        )?;
        if !seen.insert(name) || !pinned {
            return Err(format!("package or manifest pin mismatch for {name}").into());
        }
        check_approval(
            db,
            generation,
            name,
            &terms::Scope::Package,
            &node["license"],
        )?;
        for file in variant["artifacts"].as_array().ok_or("invalid artifacts")? {
            if let Some(license) = file.get("license") {
                let path = file["path"].as_str().ok_or("invalid file path")?.parse()?;
                check_approval(db, generation, name, &terms::Scope::File(path), license)?;
            }
        }
    }
    if !seen.contains(package) {
        return Err("package missing from lock".into());
    }
    let index = locked_files(&table).ok_or("invalid file index")?;
    Ok(index
        .into_iter()
        .map(|((package, path), (size, digest))| Artifact {
            package,
            path,
            size,
            digest,
            import_dir: String::new(),
        })
        .collect())
}

fn check_approval(
    db: &Connection,
    generation: &str,
    package: &str,
    scope: &terms::Scope,
    license: &toml::Value,
) -> Result<()> {
    let unknown = license
        .get("expression")
        .and_then(toml::Value::as_str)
        .ok_or("missing license expression")?
        == crate::draft::UNKNOWN;
    let required = license
        .get("requires_acceptance")
        .and_then(toml::Value::as_bool)
        .ok_or("missing license acceptance policy")?;
    if required || unknown {
        let approved: bool = db.query_row(
            "SELECT coalesce(length(trim(accepted_by)), 0)>0 AND (NOT ?2 OR EXISTS(
                SELECT 1 FROM unknown_approvals a WHERE a.generation=g.generation
                AND a.lock_hash=g.lock_hash AND a.actor=g.accepted_by AND a.package=?3 AND a.scope=?4))
             FROM generations g WHERE generation=?1",
            params![generation, unknown, package, format!("{scope:?}")], |r| r.get(0),
        )?;
        if !approved {
            return Err(format!("missing approval for {package} {scope:?}").into());
        }
    }
    Ok(())
}

impl Recovery<'_> {
    fn check_space(&self, root: &Path, db: &Connection, files: &[Artifact]) -> Result<()> {
        let mut verified: HashSet<_> = files.iter().map(|f| f.digest.clone()).collect();
        for replacement in &self.replacements {
            verified.remove(&replacement.file.digest);
        }
        let estimate =
            crate::capacity::estimate(files.iter().map(|f| (&f.digest, f.size)), &verified)?;
        let required = if self.rebuild {
            estimate.required
        } else {
            estimate.missing_blobs + crate::capacity::RESERVE
        };
        let reserved: i64 =
            db.query_row("SELECT coalesce(sum(reserved),0) FROM jobs", [], |r| {
                r.get(0)
            })?;
        let available = space::available(root)?.saturating_sub(reserved.try_into()?);
        if available < required {
            return Err(
                format!("NO_SPACE: repair needs {required} bytes, {available} available").into(),
            );
        }
        Ok(())
    }

    fn restore_blobs(&self, root: &Path, job: &Path, next: &str) -> Result<()> {
        for replacement in &self.replacements {
            let source = replacement
                .source
                .as_deref()
                .ok_or("missing repair source")?;
            stage_blob(root, job, root, source, replacement.file)?;
        }
        for replacement in &self.replacements {
            let file = replacement.file;
            let blob = store::blob_path(root, &file.digest);
            directory(root, blob.parent().unwrap(), true)?;
            let guard = open_lock(root, &format!("blob-{}", file.digest))?;
            guard.try_lock()?;
            if replacement.quarantine {
                move_mismatch(root, next, file)?;
            }
            ensure_absent(&blob)?;
            fs::rename(job.join(format!("{}.part", file.digest)), &blob)?;
            sync_directory(blob.parent().unwrap())?;
            sync_directory(job)?;
        }
        Ok(())
    }
}

fn quarantine(root: &Path, next: &str, file: &Artifact) -> Result<()> {
    let guard = open_lock(root, &format!("blob-{}", file.digest))?;
    guard.try_lock()?;
    move_mismatch(root, next, file)
}

fn move_mismatch(root: &Path, next: &str, file: &Artifact) -> Result<()> {
    let blob = store::blob_path(root, &file.digest);
    let handle = open(root, &blob)?;
    if let Some(observed) = NonZeroU64::new(handle.metadata()?.len())
        && file.digest.verify_artifact(handle, observed)?
    {
        if observed != file.size {
            return Err(EstimateError::ConflictingSizes.into());
        }
        return Err("blob changed during repair, retry".into());
    }
    let trash = root.join("trash").join("quarantine");
    directory(root, &trash, true)?;
    let dest = trash.join(format!("{}-{next}", file.digest));
    ensure_absent(&dest)?;
    fs::rename(&blob, dest)?;
    sync_directory(&trash)?;
    sync_directory(trash.parent().unwrap())?;
    sync_directory(blob.parent().unwrap())?;
    Ok(())
}

fn replace_registration_preserving_priority(db: &Connection, old: &str, new: &str) -> Result<()> {
    db.execute(
        "UPDATE generations SET generation=? WHERE generation=?",
        [new, old],
    )?;
    db.execute(
        "INSERT INTO generations SELECT ?,lock_text,lock_hash,accepted_by,installed_at
         FROM generations WHERE generation=?",
        [old, new],
    )?;
    for statement in [
        "INSERT INTO files SELECT ?,package,path,size,digest FROM files WHERE generation=?",
        "INSERT INTO packages SELECT ?,package,version,variant FROM packages WHERE generation=?",
        "INSERT INTO metadata SELECT ?,package,kind,value,source FROM metadata WHERE generation=?",
        "INSERT INTO unknown_approvals SELECT ?,package,scope,lock_hash,actor,approved_at
         FROM unknown_approvals WHERE generation=?",
        "UPDATE owners SET generation=? WHERE generation=?",
        "UPDATE current SET generation=? WHERE generation=?",
    ] {
        db.execute(statement, [new, old])?;
    }
    Ok(())
}
