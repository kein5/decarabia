//! Check target OS and architecture across the selected packages.
//! Format and runtime compatibility must be checked separately.

use crate::manifest::PackageId;

/// The platform lists of one selected variant.
#[derive(Clone, Copy, Debug)]
pub struct Requirements<'a> {
    pub package: &'a PackageId,
    pub os: &'a [&'a str],
    pub arch: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Os,
    Arch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Compatible,
    Unknown,
    Incompatible,
}

/// A missing actual value means detection was inconclusive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Issue<'a> {
    pub package: &'a PackageId,
    pub field: Field,
    pub allowed: &'a [&'a str],
    pub actual: Option<&'a str>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Report<'a> {
    pub issues: Vec<Issue<'a>>,
}

impl Status {
    /// Incompatible takes precedence over unknown. Empty input is compatible.
    pub fn overall(checks: impl IntoIterator<Item = Self>) -> Self {
        let mut result = Self::Compatible;
        for check in checks {
            match check {
                Self::Incompatible => return Self::Incompatible,
                Self::Unknown => result = Self::Unknown,
                Self::Compatible => {}
            }
        }
        result
    }
}

impl Report<'_> {
    /// A known mismatch blocks the plan even if another field is unknown.
    pub fn status(&self) -> Status {
        Status::overall(self.issues.iter().map(|issue| {
            if issue.actual.is_some() || issue.allowed.is_empty() {
                Status::Incompatible
            } else {
                Status::Unknown
            }
        }))
    }
}

/// Supply all roots and dependencies in plan order, using manifest names.
/// Each field must match one of its alternatives on every selected variant.
pub fn check<'a>(
    os: Option<&'a str>,
    arch: Option<&'a str>,
    plan: impl IntoIterator<Item = Requirements<'a>>,
) -> Report<'a> {
    let mut issues = Vec::new();
    for item in plan {
        for (field, allowed, actual) in [(Field::Os, item.os, os), (Field::Arch, item.arch, arch)] {
            if !actual.is_some_and(|value| allowed.contains(&value)) {
                issues.push(Issue {
                    package: item.package,
                    field,
                    allowed,
                    actual,
                });
            }
        }
    }
    Report { issues }
}

/// Estimated or available memory in MiB. Each unknown value is `None`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryMiB {
    pub ram: Option<u64>,
    pub vram: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryKind {
    Ram,
    Vram,
}

/// An advisory shortfall for one variant. It does not affect [`Status`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryWarning {
    pub kind: MemoryKind,
    pub estimated_mib: u64,
    pub available_mib: u64,
}

impl MemoryMiB {
    /// Report known estimates that exceed available memory, RAM first.
    pub fn warnings(self, available: Self) -> Vec<MemoryWarning> {
        let mut warnings = Vec::new();
        for (kind, estimate, capacity) in [
            (MemoryKind::Ram, self.ram, available.ram),
            (MemoryKind::Vram, self.vram, available.vram),
        ] {
            if let (Some(estimated_mib), Some(available_mib)) = (estimate, capacity)
                && estimated_mib > available_mib
            {
                warnings.push(MemoryWarning {
                    kind,
                    estimated_mib,
                    available_mib,
                });
            }
        }
        warnings
    }
}
