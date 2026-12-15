//! Check raw content against pinned manifest metadata.

use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fmt::{self, Write},
    io::{self, Read},
    num::NonZeroU64,
    str::FromStr,
};

/// A file or license text SHA-256 in canonical manifest form.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Sha256Digest(String);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidDigest;

impl fmt::Display for InvalidDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected 64 lowercase hexadecimal digits")
    }
}

impl Error for InvalidDigest {}

impl FromStr for Sha256Digest {
    type Err = InvalidDigest;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() != 64
            || !value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(InvalidDigest);
        }
        Ok(Self(value.to_owned()))
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Sha256Digest {
    /// Hash the exact bytes of a manifest, lock file, or license text.
    /// Compare against the pin before decoding or normalizing the content.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self::from_hash(Sha256::digest(bytes))
    }

    fn from_hash(hash: sha2::digest::Output<Sha256>) -> Self {
        let mut hex = String::with_capacity(64);
        for byte in hash {
            write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
        }
        Self(hex)
    }

    /// Read a complete artifact from its beginning. Return false for a size
    /// or hash mismatch and propagate read errors separately. Consume at most
    /// one byte beyond the declared length.
    pub fn verify_artifact(&self, mut reader: impl Read, size: NonZeroU64) -> io::Result<bool> {
        let mut remaining = size.get();
        let mut hash = Sha256::new();
        let mut buffer = [0; 16384];
        loop {
            let limit = remaining.saturating_add(1).min(buffer.len() as u64) as usize;
            let count = match reader.read(&mut buffer[..limit]) {
                Ok(0) => break,
                Ok(count) => count,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if count as u64 > remaining {
                return Ok(false);
            }
            remaining -= count as u64;
            hash.update(&buffer[..count]);
        }
        Ok(remaining == 0 && Self::from_hash(hash.finalize()) == *self)
    }
}
