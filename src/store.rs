//! Per-user store layout and reference tracking.

pub mod references;

use crate::integrity::Sha256Digest;
use std::{
    env,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

/// Resolve the configured store root. An explicit override must be absolute.
/// The caller must still check filesystem locality and permissions before use.
pub fn root() -> io::Result<PathBuf> {
    resolve(|name| env::var_os(name))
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
