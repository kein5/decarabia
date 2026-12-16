use caseless::Caseless;
use std::{error::Error, fmt, str::FromStr};
use unicode_normalization::UnicodeNormalization;

/// A single artifact path or Hub file name, with its original spelling.
/// This checks syntax only. Callers still need collision and filesystem checks.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RelativeFile(String);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidRelativeFile;

impl fmt::Display for InvalidRelativeFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a portable slash-separated relative file name")
    }
}

impl Error for InvalidRelativeFile {}

fn reserved_device(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    // Windows also treats superscript 1, 2 and 3 as device numbers.
    matches!(
        stem.strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT")),
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

impl FromStr for RelativeFile {
    type Err = InvalidRelativeFile;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        // Native path iteration can discard empty and dot components.
        for part in value.split('/') {
            if part.is_empty()
                || part.ends_with('.')
                || part.ends_with(char::is_whitespace)
                || part.bytes().any(|b| b < 32 || br#"\:<>"|?*"#.contains(&b))
                || reserved_device(part)
            {
                return Err(InvalidRelativeFile);
            }
        }
        Ok(Self(value.to_owned()))
    }
}

impl RelativeFile {
    /// Compare canonical equivalents and case variants without changing the stored path.
    pub(super) fn collision_key(&self) -> String {
        self.0.chars().nfd().default_case_fold().nfd().collect()
    }
}

impl fmt::Display for RelativeFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
