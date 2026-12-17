//! Select releases and validate required dependencies before locking.

use crate::manifest::{InvalidVersion, PackageId, PackageVersion};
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

/// One comparison in a normalized version requirement. Supply all comparisons
/// from all known requests for the same package and selected variant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Constraint {
    Exact(PackageVersion),
    Greater(PackageVersion),
    AtLeast(PackageVersion),
    Less(PackageVersion),
    AtMost(PackageVersion),
}

impl Constraint {
    pub fn matches(&self, version: &PackageVersion) -> bool {
        match self {
            Self::Exact(bound) => version == bound,
            Self::Greater(bound) => version > bound,
            Self::AtLeast(bound) => version >= bound,
            Self::Less(bound) => version < bound,
            Self::AtMost(bound) => version <= bound,
        }
    }
}

/// Zero-based index of the first invalid comparison.
#[derive(Debug, Eq, PartialEq)]
pub struct InvalidComparison(pub usize);

impl fmt::Display for InvalidComparison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid version comparison at index {}", self.0)
    }
}

impl Error for InvalidComparison {}

/// Parse comma-separated comparisons in input order. The operators
/// `=`, `>`, `>=`, `<`, and `<=` require a full stable [`PackageVersion`].
/// Whitespace may surround each entry and follow the operator.
/// Bare versions are unsupported.
///
/// A caret accepts one to three components. The inclusive lower bound fills
/// missing components with zeros. The exclusive upper bound increments the
/// first nonzero component, or the last supplied component if all are zero,
/// and resets later components to zero. For example, `^0.0` means
/// `>=0.0.0, <0.1.0`.
pub fn parse_comparisons(expression: &str) -> Result<Vec<Constraint>, InvalidComparison> {
    let mut constraints = Vec::new();
    for (index, entry) in expression.split(',').enumerate() {
        let entry = entry.trim();
        let end = entry
            .find(|c| !matches!(c, '=' | '>' | '<' | '^'))
            .ok_or(InvalidComparison(index))?;
        let (operator, version) = entry.split_at(end);
        let version = version.trim_start();
        let comparison = match operator {
            "^" => {
                constraints.extend(caret_bounds(version).map_err(|_| InvalidComparison(index))?);
                continue;
            }
            "=" => Constraint::Exact,
            ">" => Constraint::Greater,
            ">=" => Constraint::AtLeast,
            "<" => Constraint::Less,
            "<=" => Constraint::AtMost,
            _ => return Err(InvalidComparison(index)),
        };
        let version = version.parse().map_err(|_| InvalidComparison(index))?;
        constraints.push(comparison(version));
    }
    Ok(constraints)
}

fn caret_bounds(version: &str) -> Result<[Constraint; 2], InvalidVersion> {
    let mut parts = ["0"; 3];
    let mut last = 0;
    for (index, part) in version.split('.').enumerate() {
        *parts.get_mut(index).ok_or(InvalidVersion)? = part;
        last = index;
    }
    let lower = parts.join(".").parse()?;
    let bump = parts.iter().position(|&part| part != "0").unwrap_or(last);

    let next = increment_decimal(parts[bump]);
    parts[bump] = &next;
    parts[bump + 1..].fill("0");
    let upper = parts.join(".").parse()?;
    Ok([Constraint::AtLeast(lower), Constraint::Less(upper)])
}

fn increment_decimal(digits: &str) -> String {
    let mut next = digits.trim_end_matches('9').to_owned();
    let carry = digits.len() - next.len();
    let digit = next.pop().unwrap_or('0');
    next.push(char::from(digit as u8 + 1));
    next.extend(std::iter::repeat_n('0', carry));
    next
}

/// Select from the releases providing the requested variant. Once a version
/// is selected, only that version may satisfy later requests. On failure the
/// caller must report the conflicting request paths without backtracking.
///
/// [`project::parse`] preserves version expressions as strings. Use
/// [`parse_comparisons`] for expressions with explicit comparison operators.
///
/// ```
/// use decarabia::resolve::{parse_comparisons, select_release};
///
/// let available = ["1.9.0", "1.10.0", "2.0.0"].map(|s| s.parse().unwrap()).into();
/// let bounds = parse_comparisons(">=1.9.0, <2.0.0").unwrap();
/// let chosen = select_release(&available, &bounds, None).unwrap();
/// assert_eq!(chosen.to_string(), "1.10.0");
///
/// let later = parse_comparisons("<1.10.0").unwrap();
/// assert_eq!(select_release(&available, &later, Some(chosen)), None);
/// ```
pub fn select_release<'a>(
    available: &'a BTreeSet<PackageVersion>,
    constraints: &[Constraint],
    selected: Option<&PackageVersion>,
) -> Option<&'a PackageVersion> {
    let matches = |version: &PackageVersion| constraints.iter().all(|c| c.matches(version));
    match selected {
        Some(version) => available.get(version).filter(|v| matches(v)),
        None => available.iter().rev().find(|v| matches(v)),
    }
}
