use super::RelativeFile;
use std::{collections::HashMap, error::Error, fmt};

/// Borrowed index of one variant's artifact destinations.
#[derive(Debug)]
pub struct ArtifactRoles<'a>(HashMap<&'a str, Vec<&'a RelativeFile>>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoleError {
    BlankRole,
    MissingWeights,
    DuplicatePath,
    MissingRole,
    MultiplePaths,
}

impl fmt::Display for RoleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BlankRole => "artifact role must not be blank",
            Self::MissingWeights => "a variant needs at least one weights artifact",
            Self::DuplicatePath => "conflicting artifact destinations",
            Self::MissingRole => "no artifact has the requested role",
            Self::MultiplePaths => "multiple artifacts have the requested role",
        })
    }
}

impl Error for RoleError {}

impl<'a> ArtifactRoles<'a> {
    /// Reject canonical and case aliases and files used as directories across all roles.
    pub fn new(
        files: impl IntoIterator<Item = (&'a str, &'a RelativeFile)>,
    ) -> Result<Self, RoleError> {
        let mut roles = HashMap::<_, Vec<_>>::new();
        let mut destinations = Vec::new();
        for (role, path) in files {
            if role.trim().is_empty() {
                return Err(RoleError::BlankRole);
            }
            // A trailing slash makes a prefix match end on a component boundary.
            let mut key = path.collision_key();
            key.push('/');
            destinations.push(key);
            roles.entry(role).or_default().push(path);
        }
        destinations.sort_unstable();
        if destinations
            .windows(2)
            .any(|pair| pair[1].starts_with(&pair[0]))
        {
            return Err(RoleError::DuplicatePath);
        }
        if !roles.contains_key("weights") {
            return Err(RoleError::MissingWeights);
        }
        for paths in roles.values_mut() {
            paths.sort_unstable();
        }
        Ok(Self(roles))
    }

    /// All destinations for a role in manifest path order.
    pub fn paths(&self, role: &str) -> &[&'a RelativeFile] {
        self.0.get(role).map_or(&[], Vec::as_slice)
    }

    /// Resolve only an unambiguous single-file role.
    pub fn single(&self, role: &str) -> Result<&'a RelativeFile, RoleError> {
        match self.paths(role) {
            [] => Err(RoleError::MissingRole),
            [path] => Ok(path),
            _ => Err(RoleError::MultiplePaths),
        }
    }
}
