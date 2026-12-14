//! Identifiers and package versions used in manifests.

mod version;
pub use version::{InvalidVersion, PackageVersion};

use std::{error::Error, fmt, str::FromStr};

/// A namespace and package name separated by a single slash.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PackageId(String);

/// A single identifier local to a package.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VariantId(String);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidId {
    Package,
    Variant,
}

impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package => f.write_str("expected package ID of the form namespace/name"),
            Self::Variant => f.write_str("expected a single variant ID"),
        }?;
        f.write_str(" (each component must match [a-z0-9][a-z0-9-]*)")
    }
}

impl Error for InvalidId {}

fn valid_component(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z' | b'0'..=b'9'))
        && bytes.all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

impl FromStr for PackageId {
    type Err = InvalidId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (namespace, name) = value.split_once('/').ok_or(InvalidId::Package)?;
        if !valid_component(namespace) || !valid_component(name) {
            return Err(InvalidId::Package);
        }
        Ok(Self(value.to_owned()))
    }
}

impl FromStr for VariantId {
    type Err = InvalidId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if !valid_component(value) {
            return Err(InvalidId::Variant);
        }
        Ok(Self(value.to_owned()))
    }
}

impl fmt::Display for PackageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for VariantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

mod roles;
pub use roles::{ArtifactRoles, RoleError};

mod relative_file;
pub use relative_file::{InvalidRelativeFile, RelativeFile};
