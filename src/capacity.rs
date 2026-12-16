//! Storage and transfer estimates for a new generation, in bytes.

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
            Self::Overflow => "byte estimate exceeds u64 bytes",
        })
    }
}
impl Error for EstimateError {}

fn first_missing<'a>(
    unique: &mut HashMap<&'a Sha256Digest, NonZeroU64>,
    verified: &HashSet<Sha256Digest>,
    digest: &'a Sha256Digest,
    size: NonZeroU64,
) -> Result<bool, EstimateError> {
    match unique.insert(digest, size) {
        Some(previous) if previous != size => Err(EstimateError::ConflictingSizes),
        Some(_) => Ok(false),
        None => Ok(!verified.contains(digest)),
    }
}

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
        if first_missing(&mut unique, verified, digest, size)? {
            missing_blobs = missing_blobs
                .checked_add(bytes)
                .ok_or(EstimateError::Overflow)?;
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

/// Durable progress for the selected download source, size and digest.
#[derive(Clone, Copy, Debug)]
pub struct Checkpoint<'a> {
    pub committed: u64,
    pub on_disk: u64,
    pub etag: Option<&'a [u8]>,
}

/// Estimate remaining HTTP payload bytes for the planned remote files.
/// Supply only checkpoints matching the selected source and pinned metadata.
/// Assumes successful resume and local verification. Retries or a full fallback
/// can increase traffic. Always use `estimate` for disk reservations.
///
/// Two destinations share one 10-byte file. The checkpoint covers 4 of
/// the 7 bytes on disk, so the download resumes at byte offset 4.
/// The remaining 6 bytes transfer only once. [`estimate`]
/// still counts space for the full blob and both copies, plus [`RESERVE`].
///
/// ```
/// use decarabia::capacity::{Checkpoint, RESERVE, estimate, estimate_transfer};
/// use decarabia::integrity::Sha256Digest;
/// use std::collections::{HashMap, HashSet};
/// use std::num::NonZeroU64;
///
/// let digest = Sha256Digest::from_bytes(b"0123456789");
/// let files = [(&digest, NonZeroU64::new(10).unwrap()); 2];
/// let verified = HashSet::new();
/// let checkpoint = Checkpoint {
///     committed: 4,
///     on_disk: 7,
///     etag: Some(b"\"v1\""),
/// };
/// let checkpoints = HashMap::from([(digest.clone(), checkpoint)]);
///
/// assert_eq!(estimate_transfer(files, &verified, &checkpoints), Ok(6));
/// assert_eq!(estimate(files, &verified).unwrap().required, RESERVE + 30);
/// ```
pub fn estimate_transfer<'a>(
    files: impl IntoIterator<Item = (&'a Sha256Digest, NonZeroU64)>,
    verified: &HashSet<Sha256Digest>,
    checkpoints: &HashMap<Sha256Digest, Checkpoint<'_>>,
) -> Result<u64, EstimateError> {
    use crate::resume::{Recovery, recover};

    let mut unique = HashMap::new();
    let mut total = 0u64;
    for (digest, size) in files {
        if !first_missing(&mut unique, verified, digest, size)? {
            continue;
        }
        let remaining = match checkpoints.get(digest) {
            None => size.get(),
            Some(checkpoint) => match recover(
                size,
                checkpoint.committed,
                checkpoint.on_disk,
                checkpoint.etag,
            ) {
                Recovery::Restart => size.get(),
                Recovery::Resume { offset, .. } => size.get() - offset.get(),
                Recovery::Verify => 0,
            },
        };
        total = total
            .checked_add(remaining)
            .ok_or(EstimateError::Overflow)?;
    }
    Ok(total)
}
