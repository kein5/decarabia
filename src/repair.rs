//! Plan repairs for one pinned digest without modifying existing files.

use crate::integrity::{CopyStatus, Sha256Digest};
use std::{error::Error, fmt, io::ErrorKind};

#[derive(Debug, Eq, PartialEq)]
pub enum BlobAction<'a> {
    Keep,
    /// Copy this view into private staging and verify the copy before publication.
    CopyView(usize),
    /// Requires a separate check of consent and source access.
    FetchPinned,
    MissingOffline(&'a Sha256Digest),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Plan<'a> {
    pub quarantine_blob: bool,
    pub blob: BlobAction<'a>,
    /// Indices of views requiring a new generation once the blob is verified.
    pub rebuild_views: Vec<usize>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ReadError {
    Blob(ErrorKind),
    View(usize, ErrorKind),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blob(kind) => write!(f, "cannot read blob: {kind}"),
            Self::View(index, kind) => write!(f, "cannot read view {index}: {kind}"),
        }
    }
}
impl Error for ReadError {}

/// Supply a consistent verification result for the blob and every affected
/// view, in preference order. Indices refer to this snapshot only. A read
/// failure cannot establish corruption and blocks planning for this digest.
pub fn plan<'a>(
    digest: &'a Sha256Digest,
    blob: CopyStatus,
    views: &[CopyStatus],
    offline: bool,
) -> Result<Plan<'a>, ReadError> {
    use CopyStatus::*;
    if let Unreadable(kind) = blob {
        return Err(ReadError::Blob(kind));
    }
    let mut rebuild_views = Vec::new();
    let mut source = None;
    for (index, status) in views.iter().copied().enumerate() {
        match status {
            Verified => {
                source.get_or_insert(index);
            }
            Missing | Mismatch => rebuild_views.push(index),
            Unreadable(kind) => return Err(ReadError::View(index, kind)),
        }
    }
    let action = match (blob, source) {
        (Verified, _) => BlobAction::Keep,
        (_, Some(index)) => BlobAction::CopyView(index),
        _ if offline => BlobAction::MissingOffline(digest),
        _ => BlobAction::FetchPinned,
    };
    Ok(Plan {
        quarantine_blob: blob == Mismatch,
        blob: action,
        rebuild_views,
    })
}
