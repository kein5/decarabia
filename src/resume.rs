//! Decide how to recover a private partial file before making a request.

use std::num::NonZeroU64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recovery<'a> {
    /// Discard the partial file and fetch the entire representation.
    Restart,
    /// Truncate to the committed offset, then use Range and If-Range.
    Resume {
        offset: NonZeroU64,
        if_range: &'a [u8],
    },
    /// Truncate to the expected size, then verify the complete file locally.
    Verify,
}

/// Use only a checkpoint belonging to the same pinned source, size, and digest.
/// The ETag is the field value without surrounding HTTP whitespace.
/// Never use bytes beyond the last durable checkpoint.
pub fn recover(
    expected: NonZeroU64,
    committed: u64,
    on_disk: u64,
    etag: Option<&[u8]>,
) -> Recovery<'_> {
    let Some(offset) = NonZeroU64::new(committed) else {
        return Recovery::Restart;
    };
    if on_disk < committed || offset > expected {
        return Recovery::Restart;
    }
    if offset == expected {
        return Recovery::Verify;
    }
    match etag {
        Some(tag @ [b'"', opaque @ .., b'"'])
            if opaque
                .iter()
                .all(|b| matches!(b, 0x21 | 0x23..=0x7e | 0x80..=0xff)) =>
        {
            Recovery::Resume {
                offset,
                if_range: tag,
            }
        }
        _ => Recovery::Restart,
    }
}
