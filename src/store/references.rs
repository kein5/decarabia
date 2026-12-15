//! Recompute blob references from a consistent snapshot of the store graph.

use crate::integrity::Sha256Digest;
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Kind {
    Installation,
    Pin,
    Lease,
    Job,
}

/// One reference row. The target identifies a node in this snapshot.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Root<'a> {
    pub owner: &'a str,
    pub kind: Kind,
    pub target: &'a str,
}

/// A generation, package, or pending plan and its outgoing references.
#[derive(Debug, Default)]
pub struct Node<'a> {
    pub files: Vec<Sha256Digest>,
    pub dependencies: Vec<&'a str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MissingNode(pub String);

impl fmt::Display for MissingNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "missing reference target: {}", self.0)
    }
}

impl Error for MissingNode {}

/// Count each distinct owner/kind/target at most once per reachable digest.
/// A dangling reference invalidates the entire result. The caller must supply
/// all active roots, including leases and pending jobs, under the store lock.
pub fn blob_counts<'a>(
    nodes: &'a HashMap<&str, Node<'_>>,
    roots: &[Root<'_>],
) -> Result<HashMap<&'a Sha256Digest, usize>, MissingNode> {
    let mut counts = HashMap::new();
    let mut distinct = HashSet::new();
    for root in roots {
        if !distinct.insert(root) {
            continue;
        }
        let mut pending = vec![root.target];
        let mut visited = HashSet::new();
        let mut files = HashSet::new();
        while let Some(target) = pending.pop() {
            if !visited.insert(target) {
                continue;
            }
            let node = nodes
                .get(target)
                .ok_or_else(|| MissingNode(target.to_owned()))?;
            files.extend(node.files.iter());
            pending.extend(node.dependencies.iter().copied());
        }
        for digest in files {
            *counts.entry(digest).or_default() += 1;
        }
    }
    Ok(counts)
}
