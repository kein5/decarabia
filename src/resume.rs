//! Recover a private partial file and validate responses to range requests.

use std::{
    fs::File,
    io::{self, Seek, SeekFrom},
    num::NonZeroU64,
    time::Duration,
};

/// Return the retry delay without sleeping or making a network request.
/// Pass zero retries on the first disconnect. On `None`, mark the download interrupted.
pub fn disconnect_retry_delay(retries_used: usize) -> Option<Duration> {
    [1, 2, 4]
        .get(retries_used)
        .copied()
        .map(Duration::from_secs)
}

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
        Some(tag) if strong_etag(tag) => Recovery::Resume {
            offset,
            if_range: tag,
        },
        _ => Recovery::Restart,
    }
}

/// Prepare an exclusively locked private partial file for the next operation.
/// The caller must open it read/write without following links and supply a
/// checkpoint for this exact source, size and digest. Restart discards all
/// bytes. Verify rewinds for a full digest check. Resume seeks to the committed
/// offset. Only append after validating the response.
pub fn prepare_partial<'a>(
    file: &mut File,
    expected: NonZeroU64,
    committed: u64,
    etag: Option<&'a [u8]>,
) -> io::Result<Recovery<'a>> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular partial file",
        ));
    }
    let action = recover(expected, committed, metadata.len(), etag);
    let (keep, position) = match action {
        Recovery::Restart => (0, 0),
        Recovery::Resume { offset, .. } => (offset.get(), offset.get()),
        Recovery::Verify => (expected.get(), 0),
    };
    if metadata.len() > keep {
        file.set_len(keep)?;
    }
    file.seek(SeekFrom::Start(position))?;
    Ok(action)
}

/// Parsed byte positions in a single Content-Range. The end is inclusive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContentRange {
    pub start: u64,
    pub end: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponseAction {
    Append,
    Replace,
    /// Discard the partial file and make one unconditional full request.
    RetryFull,
    /// Do not write the body. Report the HTTP or length error to the caller.
    Reject,
}

impl Recovery<'_> {
    /// Validate a staged identity response to a resume request before writing it.
    /// The transport must stop reading on overflow. Count actual body bytes,
    /// not Content-Length, and verify the final file against its digest.
    pub fn response_action(
        self,
        expected: NonZeroU64,
        status: u16,
        etag: Option<&[u8]>,
        range: Option<ContentRange>,
        received: u64,
    ) -> ResponseAction {
        use ResponseAction::*;
        let Self::Resume { offset, if_range } = self else {
            return Reject;
        };
        let size = expected.get();
        if offset.get() >= size || received > size {
            return Reject;
        }
        match status {
            200 if received == size => Replace,
            416 => RetryFull,
            206 => {
                let Some(range) = range else { return RetryFull };
                if etag != Some(if_range)
                    || !strong_etag(if_range)
                    || range.start != offset.get()
                    || range.total != size
                    || range.end < range.start
                    || range.end >= size
                {
                    return RetryFull;
                }
                if received > size - range.start {
                    return Reject;
                }
                if received != range.end - range.start + 1 {
                    return RetryFull;
                }
                Append
            }
            _ => Reject,
        }
    }
}

fn strong_etag(tag: &[u8]) -> bool {
    matches!(tag, [b'"', opaque @ .., b'"'] if opaque.iter().all(|b| matches!(b, 0x21 | 0x23..=0x7e | 0x80..=0xff)))
}

impl ContentRange {
    /// Parse one Content-Range field value for a 206 response, without outer
    /// HTTP whitespace. Unknown lengths and unsatisfied ranges cannot be
    /// matched against a pinned file, so they return None for response_action.
    pub fn parse(value: &str) -> Option<Self> {
        fn position(s: &str) -> Option<u64> {
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse().ok()
        }

        let (unit, range) = value.split_once(' ')?;
        if !unit.eq_ignore_ascii_case("bytes") {
            return None;
        }
        let (bounds, total) = range.split_once('/')?;
        let (start, end) = bounds.split_once('-')?;
        let start = position(start)?;
        let end = position(end)?;
        let total = position(total)?;
        (start <= end && end < total).then_some(Self { start, end, total })
    }
}
