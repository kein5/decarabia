//! Read project requests before dependency resolution.

use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, VariantId},
};
use std::{collections::BTreeMap, error::Error, fmt};
use toml::Value;

#[derive(Debug, Eq, PartialEq)]
pub struct Project {
    pub id: String,
    pub requirements: Vec<Requirement>,
    pub request_sha256: Sha256Digest,
}

impl Project {
    /// Group requirements by package ID, preserving declaration order within each group.
    pub fn requirements_by_id(&self) -> BTreeMap<&PackageId, Vec<&Requirement>> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for requirement in &self.requirements {
            groups.entry(&requirement.id).or_default().push(requirement);
        }
        groups
    }

    /// In package ID order, return the first declaration and the first one
    /// that requests a different variant of the same package.
    pub fn first_variant_conflict(&self) -> Option<(&Requirement, &Requirement)> {
        self.requirements_by_id().into_values().find_map(|group| {
            let (&first, remaining) = group.split_first()?;
            remaining
                .iter()
                .copied()
                .find(|other| other.variant != first.variant)
                .map(|other| (first, other))
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct Requirement {
    pub id: PackageId,
    /// Original nonblank expression. Validate its range syntax during resolution.
    pub version: String,
    pub variant: VariantId,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ProjectError {
    InvalidToml,
    UnsupportedSchema,
    InvalidProjectId,
    InvalidRequirements,
    InvalidField { index: usize, field: &'static str },
    UnknownField { location: String, key: String },
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToml => f.write_str("expected a UTF-8 TOML project"),
            Self::UnsupportedSchema => f.write_str("expected schema_version = 1"),
            Self::InvalidProjectId => f.write_str("missing or invalid project.id"),
            Self::InvalidRequirements => f.write_str("expected a requirements array"),
            Self::InvalidField { index, field } => {
                write!(f, "missing or invalid requirements[{index}].{field}")
            }
            Self::UnknownField { location, key } => write!(f, "unknown field {location}.{key:?}"),
        }
    }
}

impl Error for ProjectError {}

fn nonblank(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

fn check_fields(
    table: &toml::Table,
    location: impl fmt::Display,
    allowed: &[&str],
) -> Result<(), ProjectError> {
    if let Some(key) = table.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(ProjectError::UnknownField {
            location: location.to_string(),
            key: key.clone(),
        });
    }
    Ok(())
}

/// Preserve declaration order and repeated constraints. Hash the input bytes
/// directly so even a comment change invalidates a previously locked request.
pub fn parse(bytes: &[u8]) -> Result<Project, ProjectError> {
    use ProjectError::*;
    let table = str::from_utf8(bytes)
        .map_err(|_| InvalidToml)?
        .parse::<toml::Table>()
        .map_err(|_| InvalidToml)?;
    if table.get("schema_version").and_then(Value::as_integer) != Some(1) {
        return Err(UnsupportedSchema);
    }
    check_fields(
        &table,
        "root",
        &["schema_version", "project", "requirements"],
    )?;
    let project = table
        .get("project")
        .and_then(Value::as_table)
        .ok_or(InvalidProjectId)?;
    check_fields(project, "project", &["id"])?;
    let id = project
        .get("id")
        .and_then(nonblank)
        .ok_or(InvalidProjectId)?;
    let entries = table
        .get("requirements")
        .and_then(Value::as_array)
        .ok_or(InvalidRequirements)?;
    let mut requirements = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let entry = entry
            .as_table()
            .ok_or(InvalidField { index, field: "id" })?;
        check_fields(
            entry,
            format_args!("requirements[{index}]"),
            &["id", "version", "variant"],
        )?;
        let field = |name| {
            entry
                .get(name)
                .and_then(nonblank)
                .ok_or(InvalidField { index, field: name })
        };
        requirements.push(Requirement {
            id: field("id")?
                .parse()
                .map_err(|_| InvalidField { index, field: "id" })?,
            version: field("version")?.to_owned(),
            variant: field("variant")?.parse().map_err(|_| InvalidField {
                index,
                field: "variant",
            })?,
        });
    }
    Ok(Project {
        id: id.to_owned(),
        requirements,
        request_sha256: Sha256Digest::from_bytes(bytes),
    })
}

/// The first invalid version comparison in declaration order.
#[derive(Debug, Eq, PartialEq)]
pub struct InvalidRequirementVersion {
    /// Zero-based index in the project's requirements.
    pub requirement: usize,
    /// Zero-based index in the requirement's comma-separated version expression.
    pub comparison: usize,
}

impl fmt::Display for InvalidRequirementVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid comparison at index {} in requirements[{}].version",
            self.comparison, self.requirement
        )
    }
}

impl Error for InvalidRequirementVersion {}

/// Version bounds in declaration order for each package and variant.
pub type TargetConstraints<'a> =
    std::collections::BTreeMap<(&'a PackageId, &'a VariantId), Vec<super::Constraint>>;

impl Project {
    /// Group repeated requirements by target. Check variant conflicts separately.
    pub fn constraints_by_target(
        &self,
    ) -> Result<TargetConstraints<'_>, InvalidRequirementVersion> {
        let mut targets = TargetConstraints::new();
        for (requirement, bounds) in self.requirements.iter().zip(self.version_constraints()?) {
            targets
                .entry((&requirement.id, &requirement.variant))
                .or_default()
                .extend(bounds);
        }
        Ok(targets)
    }

    /// Parse one group of version constraints per requirement declaration in input order.
    pub fn version_constraints(
        &self,
    ) -> Result<Vec<Vec<super::Constraint>>, InvalidRequirementVersion> {
        self.requirements
            .iter()
            .enumerate()
            .map(|(requirement, entry)| {
                super::parse_comparisons(&entry.version).map_err(|invalid| {
                    InvalidRequirementVersion {
                        requirement,
                        comparison: invalid.0,
                    }
                })
            })
            .collect()
    }
}
