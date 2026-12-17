//! Per-user store layout and reference tracking.

pub mod references;

use crate::{integrity::Sha256Digest, manifest::RelativeFile};
use std::{
    env,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

/// Compute the SQLite path without opening or creating the database.
pub fn database_path(root: &Path) -> PathBuf {
    root.join("db.sqlite3")
}

/// Resolve the configured store root. An explicit override must be absolute.
/// The caller must still check filesystem locality and permissions before use.
pub fn root() -> io::Result<PathBuf> {
    resolve(|name| env::var_os(name))
}

fn is_portable_component(name: &str) -> bool {
    !name.contains('/') && name.parse::<crate::manifest::RelativeFile>().is_ok()
}

/// Compute a job's partial download path without accessing the filesystem.
/// The caller must choose a unique job name for each job in this store.
/// Returns `InvalidInput` unless the name is a single portable path component.
pub fn partial_path(root: &Path, job: &str, digest: &Sha256Digest) -> io::Result<PathBuf> {
    if !is_portable_component(job) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a single portable job name",
        ));
    }
    Ok(root
        .join("staging")
        .join(job)
        .join(format!("{digest}.part")))
}

/// Compute a package file's view path without accessing the filesystem.
/// The caller must choose a unique name for each generation in this store.
/// Returns `InvalidInput` for a nonportable generation name or package ID.
pub fn view_path(
    root: &Path,
    generation: &str,
    package: &crate::manifest::PackageId,
    path: &crate::manifest::RelativeFile,
) -> io::Result<PathBuf> {
    if !is_portable_component(generation) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a single portable generation name",
        ));
    }
    let package = package.to_string();
    if package.parse::<crate::manifest::RelativeFile>().is_err() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a portable package ID",
        ));
    }
    Ok(root
        .join("views")
        .join(generation)
        .join(package)
        .join(path.to_string()))
}

/// Compute the CAS destination without accessing the filesystem.
/// A path alone does not establish that its contents have been verified.
pub fn blob_path(root: &Path, digest: &Sha256Digest) -> PathBuf {
    let hex = digest.to_string();
    root.join("blobs").join("sha256").join(&hex[..2]).join(hex)
}

/// Compute the separate destination for verified license text.
pub fn terms_path(root: &Path, digest: &Sha256Digest) -> PathBuf {
    root.join("terms").join("sha256").join(digest.to_string())
}

/// Compute the manifest path within a catalog snapshot without accessing the filesystem.
pub fn manifest_path(root: &Path, snapshot: &Sha256Digest, path: &RelativeFile) -> PathBuf {
    root.join("catalog")
        .join(snapshot.to_string())
        .join(path.to_string())
}

/// Copy a local source into a fresh private staging file and verify it on disk.
///
/// The caller must open a separate, exclusive read/write file under the store
/// without following links. Only `Ok(true)` permits publication. On mismatch
/// or I/O error the caller retains the unpublished file for quarantine or cleanup.
pub fn stage_import(
    mut source: impl io::Read,
    staging: &mut std::fs::File,
    size: std::num::NonZeroU64,
    digest: &Sha256Digest,
) -> io::Result<bool> {
    use std::io::{Read, Seek};

    let metadata = staging.metadata()?;
    if !metadata.is_file() || metadata.len() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "import requires an empty regular staging file",
        ));
    }
    staging.rewind()?;
    if io::copy(&mut source.by_ref().take(size.get()), staging)? != size.get() {
        return Ok(false);
    }
    // Probe for excess input without writing beyond the reserved space.
    if io::copy(&mut source.take(1), &mut io::sink())? != 0 {
        return Ok(false);
    }
    staging.rewind()?;
    if !digest.verify_artifact(&mut *staging, size)? {
        return Ok(false);
    }
    staging.sync_all()?;
    Ok(true)
}

fn absolute(value: OsString, name: &str) -> io::Result<PathBuf> {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must be an absolute path"),
        ))
    }
}

fn resolve(mut lookup: impl FnMut(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    if let Some(path) = lookup("DECARABIA_HOME") {
        return absolute(path, "DECARABIA_HOME");
    }

    #[cfg(windows)]
    let (name, suffix) = ("LOCALAPPDATA", "Decarabia");
    #[cfg(not(windows))]
    let (name, suffix) = {
        if let Some(base) = lookup("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            return Ok(base.join("decarabia"));
        }
        ("HOME", ".local/share/decarabia")
    };

    let base = lookup(name)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} is unset")))?;
    Ok(absolute(base, name)?.join(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_has_priority_and_invalid_overrides_fail_closed() {
        let path = env::temp_dir().join("custom");
        let result = resolve(|key| {
            assert_eq!(key, "DECARABIA_HOME");
            Some(path.clone().into_os_string())
        });
        assert_eq!(result.unwrap(), path);
        for bad in ["", "relative"] {
            assert_eq!(
                resolve(|_| Some(bad.into())).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn missing_defaults_do_not_select_the_working_directory() {
        assert_eq!(
            resolve(|_| None).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn xdg_base_or_home_fallback() {
        for xdg in [None, Some(""), Some("relative"), Some("/data")] {
            let actual = resolve(|key| match key {
                "XDG_DATA_HOME" => xdg.map(Into::into),
                "HOME" => Some("/user".into()),
                _ => None,
            });
            let expected = if xdg == Some("/data") {
                "/data/decarabia"
            } else {
                "/user/.local/share/decarabia"
            };
            assert_eq!(actual.unwrap(), PathBuf::from(expected));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_uses_local_app_data() {
        let path = resolve(|key| (key == "LOCALAPPDATA").then(|| r"C:\Local".into()));
        assert_eq!(path.unwrap(), PathBuf::from(r"C:\Local\Decarabia"));
    }
}
