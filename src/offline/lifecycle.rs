//! Registrations own complete generations. Collection never follows user paths.
use super::*;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeSet, HashSet};

fn names(db: &Connection, sql: &str) -> Result<BTreeSet<String>> {
    Ok(db
        .prepare(sql)?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub(super) fn register(db: &Connection, plan: &Plan, generation: &str) -> Result<()> {
    let lock = plan.lock.parse::<Table>()?;
    let packages = lock["packages"].as_array().unwrap();
    for root in &plan.roots {
        db.execute(
            "DELETE FROM owners WHERE project=? AND root=?",
            params![plan.owner, root],
        )?;
        let mut pending = vec![root.as_str()];
        let mut seen = HashSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            db.execute(
                "INSERT INTO owners VALUES(?,?,?,?)",
                params![plan.owner, root, id, generation],
            )?;
            let node = packages
                .iter()
                .find(|p| p["id"].as_str() == Some(id))
                .ok_or("unknown dependency")?;
            if let Some(edges) = node["variant"]
                .get("dependencies")
                .and_then(toml::Value::as_array)
            {
                for edge in edges {
                    pending.push(edge["id"].as_str().unwrap())
                }
            }
        }
    }
    refresh(db)
}
fn refresh(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM current", [])?;
    db.execute("INSERT INTO current SELECT package,generation FROM (SELECT o.package,o.generation,row_number() OVER(PARTITION BY o.package ORDER BY g.rowid DESC) AS pos FROM owners o JOIN generations g USING(generation)) WHERE pos=1",[])?;
    Ok(())
}
pub fn remove(package: &str, project: Option<&str>) -> Result<String> {
    package.parse::<PackageId>()?;
    let mut db = registry::connect(&store::root()?)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut stmt = tx.prepare(
        "SELECT DISTINCT project FROM owners WHERE root=? AND (?2 IS NULL OR project=?2)",
    )?;
    let owners = stmt
        .query_map(params![package, project], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let owner = match owners.as_slice() {
        [only] => only,
        [] => return Err("no root registration".into()),
        _ => return Err(format!("select --project from {owners:?}").into()),
    };
    tx.execute(
        "DELETE FROM owners WHERE root=? AND project=?",
        params![package, owner],
    )?;
    refresh(&tx)?;
    tx.commit()?;
    Ok(format!("removed {package} from {owner:?}"))
}

fn entries(root: &Path, path: &Path) -> Result<Vec<PathBuf>> {
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    registry::directory(root, path, false)?;
    Ok(fs::read_dir(path)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<_>>()?)
}
pub(super) fn valid_generation(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn doctor() -> Result<String> {
    let root = store::root()?;
    let db = registry::connect(&root)?;
    #[cfg(feature = "hub")]
    transfer::recover_inactive(&root, &db)?;
    let mut lines = vec![];
    for generation in names(&db, "SELECT DISTINCT generation FROM owners")? {
        if let Err(e) = registry::verify_generation(&root, &db, &generation) {
            lines.push(format!("damaged {generation}: {e}"))
        }
    }
    let known = names(&db, "SELECT generation FROM generations")?;
    for path in entries(&root, &root.join("views"))? {
        let name = path.file_name().unwrap().to_string_lossy();
        if !known.contains(name.as_ref()) {
            lines.push(format!("unregistered view {name:?}"))
        }
    }
    lines.extend(names(
        &db,
        "SELECT 'job '||id||' '||state FROM jobs WHERE state NOT IN ('installed','cancelled')",
    )?);
    lines.extend(names(
        &db,
        "SELECT 'pending collection '||kind||' '||name FROM garbage",
    )?);
    let retained = entries(&root, &root.join("trash/quarantine"))?.len();
    if retained > 0 {
        lines.push(format!("excluded from gc: trash/quarantine ({retained})"));
    }
    let recorded = names(
        &db,
        "SELECT digest FROM files UNION SELECT digest FROM checkpoints WHERE digest IS NOT NULL",
    )?;
    for dir in entries(&root, &root.join("blobs/sha256"))? {
        for path in entries(&root, &dir)? {
            let name = path.file_name().unwrap().to_string_lossy();
            if !recorded.contains(name.as_ref()) {
                lines.push(format!("unregistered blob {name:?}"))
            }
        }
    }
    for path in entries(&root, &root.join("staging"))? {
        let name = path.file_name().unwrap().to_string_lossy();
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE id=? AND state NOT IN ('installed','cancelled'))",[name.as_ref()],|r|r.get::<_,bool>(0))?{
 lines.push(format!("staging {name:?}"))
 }
    }
    if lines.is_empty() {
        lines.push("ok".into())
    }
    Ok(lines.join("\n"))
}

pub(super) fn registrations_consistent(
    db: &Connection,
    generation: Option<&str>,
) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT NOT EXISTS(
           SELECT 1 FROM owners o
           LEFT JOIN packages p USING(package,generation)
           LEFT JOIN current c ON c.package=o.package
           WHERE (?1 IS NULL OR o.generation=?1) AND (p.package IS NULL OR c.package IS NULL)
         ) AND NOT EXISTS(
           SELECT 1 FROM current c
           WHERE (?1 IS NULL OR c.generation=?1) AND NOT EXISTS(
             SELECT 1 FROM owners o WHERE o.package=c.package AND o.generation=c.generation
           )
         )",
        [generation],
        |r| r.get(0),
    )
}

pub(super) fn active_job(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE state IN ('queued','downloading','verifying','materializing'))",
        [],
        |r| r.get(0),
    )
}

struct Item {
    kind: &'static str,
    name: String,
    path: PathBuf,
    bytes: u64,
}
fn candidates(root: &Path, db: &Connection) -> Result<Vec<Item>> {
    let mut items = vec![];
    let known = names(
        db,
        "SELECT digest FROM files UNION SELECT digest FROM checkpoints WHERE digest IS NOT NULL UNION SELECT name FROM garbage WHERE kind='blob'",
    )?;
    if !registrations_consistent(db, None)? {
        return Err("inconsistent references".into());
    }
    if active_job(db)? {
        return Err("active job: postpone gc".into());
    }
    let current = names(db, "SELECT DISTINCT generation FROM current")?;
    for generation in names(db, "SELECT DISTINCT generation FROM owners")? {
        if current.contains(&generation) {
            registry::require_current_view(root, db, &generation)?;
        } else {
            registry::verify_file_index(db, &generation)?;
        }
    }
    for name in names(
        db,
        "SELECT generation FROM generations EXCEPT SELECT generation FROM owners",
    )? {
        if !valid_generation(&name) {
            return Err("invalid generation".into());
        }
        let bytes: i64 = db.query_row(
            "SELECT coalesce(sum(size),0) FROM files WHERE generation=?",
            [&name],
            |r| r.get(0),
        )?;
        let path = root.join("views").join(&name);
        items.push(Item {
            kind: "view",
            name,
            path,
            bytes: bytes.try_into()?,
        });
    }
    let live = names(
        db,
        "SELECT digest FROM files WHERE generation IN (SELECT generation FROM owners) UNION SELECT digest FROM checkpoints JOIN jobs ON job=id WHERE digest IS NOT NULL AND state NOT IN ('installed','cancelled')",
    )?;
    for dir in entries(root, &root.join("blobs/sha256"))? {
        for path in entries(root, &dir)? {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let digest = name.parse::<Sha256Digest>()?;
            if store::blob_path(root, &digest) != path || !registry::regular(&path)? {
                return Err("unexpected CAS entry".into());
            }
            if known.contains(&name) && !live.contains(&name) {
                items.push(Item {
                    kind: "blob",
                    name,
                    bytes: fs::metadata(&path)?.len(),
                    path,
                })
            }
        }
    }
    Ok(items)
}
fn check_pending_views(db: &Connection, root: &Path) -> Result<()> {
    let trash = root.join("trash");
    for generation in names(
        db,
        "SELECT name FROM garbage WHERE kind='view' INTERSECT SELECT generation FROM owners",
    )? {
        if !valid_generation(&generation) {
            return Err("invalid generation".into());
        }
        match fs::symlink_metadata(trash.join(format!("view-{generation}"))) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                registry::verify_view(root, db, &generation)
                    .map_err(|e| format!("registered view {generation}: {e}"))?;
            }
            Err(e) => return Err(e.into()),
            Ok(_) => {
                return Err(
                    format!("registered view {generation} is in trash: postpone gc").into(),
                );
            }
        }
    }
    Ok(())
}

/// Record unreachable objects before moving them. A second transaction rechecks
/// reachability, including objects reintroduced after a crash.
pub fn gc(dry: bool) -> Result<String> {
    let root = store::root()?;
    let mut db = registry::connect_existing(&root, dry)?;
    if dry {
        let tx = registry::read_transaction(&root, &mut db)?;
        return Ok(summary(&candidates(&root, &tx)?));
    }
    let guard = registry::open_lock(&root, "gc")?;
    guard.try_lock()?;
    let trash = root.join("trash");
    registry::directory(&root, &trash, true)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_pending_views(&tx, &root)?;
    for item in candidates(&root, &tx)? {
        tx.execute(
            "INSERT OR IGNORE INTO garbage VALUES(?,?)",
            params![item.kind, item.name],
        )?;
    }
    tx.commit()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = candidates(&root, &tx)?;
    check_pending_views(&tx, &root)?;
    let mut stmt = tx.prepare("SELECT kind,name FROM garbage")?;
    let pending = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let mut moved = vec![];
    for (kind, name) in pending {
        if !matches!(kind.as_str(), "blob" | "view")
            || !(valid_generation(&name) || name.parse::<Sha256Digest>().is_ok())
        {
            return Err("invalid trash entry".into());
        }
        let dest = trash.join(format!("{kind}-{name}"));
        if let Some(item) = current.iter().find(|i| i.name == name && i.kind == kind) {
            if item.path.try_exists()? {
                registry::directory(&root, item.path.parent().unwrap(), false)?;
                registry::regular(&item.path)?;
                if dest.try_exists()? {
                    return Err("trash collision".into());
                }
                fs::rename(&item.path, &dest)?;
                registry::sync_directory(&trash)?;
                registry::sync_directory(item.path.parent().unwrap())?;
            }
            if kind == "view" {
                for table in ["metadata", "files", "packages", "generations"] {
                    tx.execute(&format!("DELETE FROM {table} WHERE generation=?"), [&name])?;
                }
            }
        } else if kind == "blob" {
            let digest = name.parse::<Sha256Digest>()?;
            let original = store::blob_path(&root, &digest);
            let mut size = tx.query_row(
                "SELECT size FROM files WHERE digest=? AND generation IN (SELECT generation FROM owners) LIMIT 1",
                [&name], |r| r.get::<_, i64>(0),
            ).optional()?;
            // A checkpoint can pin a digest before the download starts.
            // Only an installed reference requires a copy to exist already.
            if size.is_none() && (original.try_exists()? || dest.try_exists()?) {
                size = tx.query_row(
                    "SELECT size FROM checkpoints JOIN jobs ON job=id WHERE digest=? AND state NOT IN ('installed','cancelled') LIMIT 1",
                    [&name], |r| r.get::<_, i64>(0),
                ).optional()?;
            }
            if let Some(size) = size {
                let size = NonZeroU64::try_from(u64::try_from(size)?)?;
                let restore = !original.try_exists()?;
                let source = if restore { &dest } else { &original };
                let file = registry::open(&root, source)
                    .map_err(|e| format!("cannot open pending blob {digest}: {e}"))?;
                if !digest
                    .verify_artifact(file, size)
                    .map_err(|e| format!("cannot verify pending blob {digest}: {e}"))?
                {
                    let location = if restore { "trash" } else { "live" };
                    return Err(format!("damaged {location} blob {digest}").into());
                }
                if restore {
                    registry::directory(&root, original.parent().unwrap(), true)?;
                    fs::rename(&dest, &original)?;
                }
            }
        }
        moved.push((kind, name, dest));
    }
    tx.commit()?;
    for (kind, name, path) in moved {
        if path.try_exists()? {
            if registry::regular(&path)? {
                fs::remove_file(&path)?
            } else {
                fs::remove_dir_all(&path)?
            }
        }
        db.execute(
            "DELETE FROM garbage WHERE kind=? AND name=?",
            params![kind, name],
        )?;
    }
    Ok(summary(&current))
}
fn summary(items: &[Item]) -> String {
    let bytes = |kind: &str| {
        items
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| i.bytes as u128)
            .sum::<u128>()
    };
    format!(
        "{} objects, views {} bytes, blobs {} bytes",
        items.len(),
        bytes("view"),
        bytes("blob")
    )
}
