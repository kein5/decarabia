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
        let mut files = HashSet::new();
        for target in reachable(nodes, vec![root.target])? {
            files.extend(nodes[target].files.iter());
        }
        for digest in files {
            *counts.entry(digest).or_default() += 1;
        }
    }
    Ok(counts)
}

fn reachable<'a>(
    nodes: &HashMap<&'a str, Node<'a>>,
    mut pending: Vec<&'a str>,
) -> Result<HashSet<&'a str>, MissingNode> {
    let mut visited = HashSet::new();
    while let Some(target) = pending.pop() {
        if !visited.insert(target) {
            continue;
        }
        let node = nodes
            .get(target)
            .ok_or_else(|| MissingNode(target.to_owned()))?;
        pending.extend(node.dependencies.iter().copied());
    }
    Ok(visited)
}

/// Logical sizes of unreachable objects, independent of physical block sharing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GcEstimate {
    pub view_bytes: u128,
    pub blob_bytes: u128,
}

/// Supply a consistent snapshot of all roots and known on-disk objects.
/// View sizes are keyed by generation node, blob sizes by content digest.
/// This dry run never authorizes deletion. Recheck reachability and locks
/// under the store lock before acting on a new snapshot.
pub fn estimate_gc(
    nodes: &HashMap<&str, Node<'_>>,
    roots: &[Root<'_>],
    views: &HashMap<&str, u64>,
    blobs: &HashMap<Sha256Digest, u64>,
) -> Result<GcEstimate, MissingNode> {
    let live = reachable(nodes, roots.iter().map(|root| root.target).collect())?;
    let mut estimate = GcEstimate::default();
    for (&id, &size) in views {
        if !nodes.contains_key(id) {
            return Err(MissingNode(id.to_owned()));
        }
        if !live.contains(id) {
            estimate.view_bytes += u128::from(size);
        }
    }
    let mut used = HashSet::new();
    for target in live {
        used.extend(nodes[target].files.iter());
    }
    for (digest, &size) in blobs {
        if !used.contains(digest) {
            estimate.blob_bytes += u128::from(size);
        }
    }
    Ok(estimate)
}
