//! Original manifest hashes for one trusted local catalog.

mod schema;

use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, PackageVersion},
};
use std::{collections::BTreeMap, error::Error, fmt};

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
        let digest = Sha256Digest::from_bytes(bytes);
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
}
