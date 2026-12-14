use std::{cmp::Ordering, error::Error, fmt, str::FromStr};

/// A stable SemVer release without build metadata.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PackageVersion(String);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidVersion;

impl fmt::Display for InvalidVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a stable major.minor.patch version without build metadata")
    }
}

impl Error for InvalidVersion {}

impl FromStr for PackageVersion {
    type Err = InvalidVersion;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut parts = value.split('.');
        for _ in 0..3 {
            let part = parts.next().ok_or(InvalidVersion)?;
            if part.is_empty()
                || (part.len() > 1 && part.starts_with('0'))
                || !part.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(InvalidVersion);
            }
        }
        if parts.next().is_some() {
            return Err(InvalidVersion);
        }
        Ok(Self(value.to_owned()))
    }
}

impl Ord for PackageVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        // Canonical decimal components compare numerically by length, then digits.
        self.0
            .split('.')
            .map(|s| (s.len(), s))
            .cmp(other.0.split('.').map(|s| (s.len(), s)))
    }
}

impl PartialOrd for PackageVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for PackageVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
