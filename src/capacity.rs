//! Conservative disk space for a new generation, in bytes.

use crate::integrity::Sha256Digest;
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    num::NonZeroU64,
};

pub const RESERVE: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpaceEstimate {
    pub missing_blobs: u64,
    pub view_copies: u64,
    /// Includes the fixed reserve. No credit for partial files or copy-on-write.
    pub required: u64,
}

impl SpaceEstimate {
    /// Check under the store lock before reserving space for this job.
    pub fn fits(&self, free: u64, reserved_by_others: u64) -> bool {
        free.saturating_sub(reserved_by_others) >= self.required
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EstimateError {
    ConflictingSizes,
    Overflow,
}

impl fmt::Display for EstimateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ConflictingSizes => "one digest has conflicting file sizes",
            Self::Overflow => "required disk space exceeds u64 bytes",
        })
    }
}
impl Error for EstimateError {}

/// Supply one entry per destination file and only fully verified CAS digests.
pub fn estimate<'a>(
    files: impl IntoIterator<Item = (&'a Sha256Digest, NonZeroU64)>,
    verified: &HashSet<Sha256Digest>,
) -> Result<SpaceEstimate, EstimateError> {
    let mut unique = HashMap::new();
    let mut view_copies = 0u64;
    let mut missing_blobs = 0u64;
    for (digest, size) in files {
        let bytes = size.get();
        match unique.insert(digest, bytes) {
            Some(previous) if previous != bytes => return Err(EstimateError::ConflictingSizes),
            None if !verified.contains(digest) => {
                missing_blobs = missing_blobs
                    .checked_add(bytes)
                    .ok_or(EstimateError::Overflow)?;
            }
            _ => {}
        }
        view_copies = view_copies
            .checked_add(bytes)
            .ok_or(EstimateError::Overflow)?;
    }
    let required = view_copies
        .checked_add(missing_blobs)
        .and_then(|n| n.checked_add(RESERVE))
        .ok_or(EstimateError::Overflow)?;
    Ok(SpaceEstimate {
        missing_blobs,
        view_copies,
        required,
    })
}
