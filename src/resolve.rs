//! Validate the required edges of selected package variants before locking.

use crate::manifest::PackageId;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    error::Error,
    fmt,
};

pub mod project;

/// Selected packages and their outgoing edges, keyed by dependency role.
/// Include leaves with an empty map so they are distinct from missing packages.
pub type Dependencies = BTreeMap<PackageId, BTreeMap<String, PackageId>>;

#[derive(Debug, Eq, PartialEq)]
pub enum DependencyError {
    Missing(Vec<PackageId>),
    Cycle(Vec<PackageId>),
}

impl fmt::Display for DependencyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (reason, path) = match self {
            Self::Missing(path) => ("missing dependency", path),
            Self::Cycle(path) => ("dependency cycle", path),
        };
        write!(f, "{reason}: ")?;
        for (index, id) in path.iter().enumerate() {
            if index > 0 {
                f.write_str(" -> ")?;
            }
            write!(f, "{id}")?;
        }
        Ok(())
    }
}

impl Error for DependencyError {}

/// Check only packages reachable from the requested roots. Visit roots by ID
/// and edges by role so a failure reports the same path on every run.
pub fn validate_dependencies(
    roots: &BTreeSet<PackageId>,
    selected: &Dependencies,
) -> Result<(), DependencyError> {
    enum Visit<'a> {
        Enter(&'a PackageId),
        Leave(&'a PackageId),
    }
    let mut complete = HashSet::new();
    let mut active = HashSet::new();
    let mut path = Vec::new();
    for root in roots {
        let mut pending = vec![Visit::Enter(root)];
        while let Some(visit) = pending.pop() {
            match visit {
                Visit::Leave(id) => {
                    path.pop();
                    active.remove(id);
                    complete.insert(id);
                }
                Visit::Enter(id) => {
                    if complete.contains(id) {
                        continue;
                    }
                    path.push(id);
                    if !active.insert(id) {
                        return Err(DependencyError::Cycle(path.into_iter().cloned().collect()));
                    }
                    let Some(edges) = selected.get(id) else {
                        return Err(DependencyError::Missing(
                            path.into_iter().cloned().collect(),
                        ));
                    };
                    pending.push(Visit::Leave(id));
                    pending.extend(edges.values().rev().map(Visit::Enter));
                }
            }
        }
    }
    Ok(())
}
