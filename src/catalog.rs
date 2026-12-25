//! Original manifest hashes for one trusted local catalog.

mod pickle;
mod schema;

pub(crate) use pickle::is_pickle_file;

use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, PackageVersion, RelativeFile},
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, fmt};

/// Supply all entries in one validated snapshot. Keep [`ManifestPins`] separate
/// to track manifests across imports.
///
/// In path order, SHA-256 hashes each original UTF-8 path followed by its
/// digest in lowercase ASCII hex. Each field starts with its byte length
/// encoded as a big-endian `u64`.
pub fn snapshot_id(entries: &BTreeMap<RelativeFile, Sha256Digest>) -> Sha256Digest {
    let mut hash = Sha256::new();
    for (path, digest) in entries {
        for field in [path.to_string(), digest.to_string()] {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }
    }
    Sha256Digest::from_hash(hash.finalize())
}

/// In-memory pins across imports. Keep the same index when comparing snapshots.
#[derive(Debug, Default)]
pub struct ManifestPins(BTreeMap<PackageId, BTreeMap<PackageVersion, Sha256Digest>>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PinError {
    InvalidToml,
    UnsupportedSchema,
    InvalidField {
        section: &'static str,
        field: String,
    },
    InvalidPackageId,
    InvalidVersion,
    Changed {
        id: PackageId,
        version: PackageVersion,
    },
}

impl fmt::Display for PinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToml => f.write_str("expected a UTF-8 TOML manifest"),
            Self::UnsupportedSchema => f.write_str("expected schema_version = 1"),
            Self::InvalidField { section, field } => {
                write!(f, "invalid or missing field {section}.{field:?}")
            }
            Self::InvalidPackageId => f.write_str("missing or invalid package.id"),
            Self::InvalidVersion => f.write_str("missing or invalid package.version"),
            Self::Changed { id, version } => write!(f, "manifest changed for {id} {version}"),
        }
    }
}

impl Error for PinError {}

impl ManifestPins {
    /// Pin a manifest by its own identity, without normalizing the source bytes.
    /// Check schema fields, package identity and variant IDs here. The caller
    /// must validate the complete manifest before admitting it to the catalog.
    pub fn pin(&mut self, bytes: &[u8]) -> Result<&Sha256Digest, PinError> {
        let (id, version, _) = Self::parse(bytes)?;
        self.record(id, version, Sha256Digest::from_bytes(bytes))
    }

    pub(crate) fn parse(
        bytes: &[u8],
    ) -> Result<(PackageId, PackageVersion, toml::Table), PinError> {
        let text = str::from_utf8(bytes).map_err(|_| PinError::InvalidToml)?;
        let table = text
            .parse::<toml::Table>()
            .map_err(|_| PinError::InvalidToml)?;
        if table
            .get("schema_version")
            .and_then(toml::Value::as_integer)
            != Some(1)
        {
            return Err(PinError::UnsupportedSchema);
        }
        let package = table
            .get("package")
            .and_then(toml::Value::as_table)
            .ok_or(PinError::InvalidPackageId)?;
        let field = |name: &str| package.get(name).and_then(toml::Value::as_str);
        let id: PackageId = field("id")
            .and_then(|s| s.parse().ok())
            .ok_or(PinError::InvalidPackageId)?;
        let version: PackageVersion = field("version")
            .and_then(|s| s.parse().ok())
            .ok_or(PinError::InvalidVersion)?;
        schema::validate_fields(&table)?;
        pickle::reject_unapproved(&table)?;
        Ok((id, version, table))
    }

    pub(crate) fn record(
        &mut self,
        id: PackageId,
        version: PackageVersion,
        digest: Sha256Digest,
    ) -> Result<&Sha256Digest, PinError> {
        if self
            .get(&id, &version)
            .is_some_and(|prior| prior != &digest)
        {
            return Err(PinError::Changed { id, version });
        }
        Ok(self
            .0
            .entry(id)
            .or_default()
            .entry(version)
            .or_insert(digest))
    }

    /// Pin a batch of manifests using the same checks as [`Self::pin`].
    /// Identical repeats are accepted. On error, all pins remain unchanged.
    pub fn pin_batch<'a>(
        &mut self,
        manifests: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<(), PinError> {
        let mut staged = Self::default();
        for bytes in manifests {
            staged.pin(bytes)?;
        }

        for (id, versions) in &staged.0 {
            for (version, digest) in versions {
                if self.get(id, version).is_some_and(|prior| prior != digest) {
                    return Err(PinError::Changed {
                        id: id.clone(),
                        version: version.clone(),
                    });
                }
            }
        }

        for (id, versions) in staged.0 {
            self.0.entry(id).or_default().extend(versions);
        }
        Ok(())
    }

    pub fn get(&self, id: &PackageId, version: &PackageVersion) -> Option<&Sha256Digest> {
        self.0.get(id)?.get(version)
    }

    /// Iterate over this package's pins across all imports in ascending version order.
    /// A pin does not imply the release is available in the current snapshot.
    pub fn pinned_releases(
        &self,
        id: &PackageId,
    ) -> impl DoubleEndedIterator<Item = (&PackageVersion, &Sha256Digest)> {
        self.0.get(id).into_iter().flatten()
    }
}
#[cfg(feature = "hub")]
pub(crate) use schema::{is_github_repo, is_github_tag, is_hub_repo};
