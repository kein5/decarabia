//! Resolve a trusted local bundle and publish verified generations.
mod clone;
mod lifecycle;
pub use lifecycle::{doctor, gc, remove};
mod plan;
mod registry;
mod space;
mod tags;
pub use tags::{filtered, tag};

use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, PackageVersion, RelativeFile},
    store,
    terms::{self, ConsentKey},
};
use std::{
    error::Error,
    fs,
    io::Write,
    num::NonZeroU64,
    path::{Path, PathBuf},
};
use toml::Table;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Artifact {
    import_dir: String,
    package: PackageId,
    path: RelativeFile,
    digest: Sha256Digest,
    size: NonZeroU64,
}

struct Plan {
    owner: String,
    roots: Vec<String>,
    job: Option<String>,
    tags: Vec<tags::Tag>,
    pins: Vec<(PackageId, PackageVersion, Sha256Digest)>,
    lock: String,
    files: Vec<Artifact>,
    terms: Vec<ConsentKey>,
    texts: std::collections::BTreeMap<Sha256Digest, String>,
    summary: String,
}

impl Plan {
    fn required(&self) -> Vec<&ConsentKey> {
        terms::missing_approvals(&self.terms, &Default::default())
    }

    fn missing(&self) -> String {
        self.required()
            .into_iter()
            .map(|key| format!("CONSENT_REQUIRED {} {:?}\n", key.package, key.scope))
            .collect()
    }
    fn hash(&self) -> String {
        Sha256Digest::from_bytes(self.lock.as_bytes()).to_string()
    }
}

/// Create a new lock. Never overwrite a previously reviewed plan.
pub fn resolve(
    project: &Path,
    bundle: &Path,
    lock: &Path,
    runtime: &str,
    version: &str,
    format: &str,
) -> Result<String> {
    let plan = plan::build(project, bundle, runtime, version, format)?;
    let mut file = fs::File::create_new(lock)?;
    file.write_all(plan.lock.as_bytes())?;
    file.sync_all()?;
    Ok(format!(
        "{}{}lock {}",
        plan.summary,
        plan.missing(),
        plan.hash()
    ))
}

fn parse_lock(bytes: &str) -> Result<Table> {
    let table = bytes.parse::<Table>()?;
    if table
        .get("schema_version")
        .and_then(toml::Value::as_integer)
        != Some(1)
    {
        return Err("expected lock schema_version = 1".into());
    }
    Ok(table)
}

fn field<'a>(table: &'a Table, key: &str) -> Result<&'a str> {
    table
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("missing lock field {key}").into())
}

/// Reconstruct the reviewed plan before opening any model files.
pub fn import(
    project: &Path,
    bundle: &Path,
    lock: &Path,
    source: &Path,
    accept: Option<&str>,
) -> std::result::Result<String, (u8, String)> {
    import_approved(project, bundle, lock, source, accept, None)
}
pub fn import_approved(
    project: &Path,
    bundle: &Path,
    lock: &Path,
    source: &Path,
    accept: Option<&str>,
    accept_unknown: Option<&str>,
) -> std::result::Result<String, (u8, String)> {
    let checked = || -> Result<Plan> {
        let bytes = fs::read_to_string(lock)?;
        let table = parse_lock(&bytes)?;
        let plan = plan::build(
            project,
            bundle,
            field(&table, "runtime")?,
            field(&table, "runtime_version")?,
            field(&table, "format")?,
        )?;
        if bytes != plan.lock {
            return Err("lock does not match project, catalog or platform".into());
        }
        Ok(plan)
    };
    let plan = checked().map_err(|e| (2, e.to_string()))?;
    let missing = plan.missing();
    if accept.is_some_and(|hash| hash != plan.hash()) {
        return Err((3, "wrong acceptance digest".into()));
    }
    if !missing.is_empty() && accept.is_none() {
        return Err((3, missing));
    }
    if plan
        .terms
        .iter()
        .any(|t| t.terms.expression == crate::draft::UNKNOWN)
    {
        crate::draft::approve(&plan.hash(), true, accept, accept_unknown).map_err(|e| (3, e))?;
    }
    registry::publish(&plan, source).map_err(|e| {
        (
            if e.is::<Mismatch>() {
                5
            } else if e.is::<crate::catalog::PinError>() {
                2
            } else {
                4
            },
            e.to_string(),
        )
    })
}

#[derive(Debug)]
struct Mismatch(PathBuf);
impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "verification failed: {}", self.0.display())
    }
}
impl Error for Mismatch {}

pub use registry::{DatabaseError, list, path, repair, verify};

#[cfg(feature = "hub")]
pub mod online;
#[cfg(feature = "hub")]
pub mod transfer;

#[cfg(test)]
#[test]
fn import_checks_lock_version_before_reading_project() -> Result<()> {
    let lock = std::env::temp_dir().join(format!("deca-lock-{}", std::process::id()));
    let missing = lock.join("missing");
    for input in ["", "schema_version = '1'", "schema_version = 2"] {
        fs::File::create_new(&lock)?.write_all(input.as_bytes())?;
        let result = import(&missing, &missing, &lock, &missing, None);
        fs::remove_file(&lock)?;
        assert_eq!(result, Err((2, "expected lock schema_version = 1".into())));
    }
    Ok(())
}
