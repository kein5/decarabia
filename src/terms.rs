//! Match existing approvals against the terms of a fixed installation plan.

use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, PackageVersion, RelativeFile, VariantId},
};
use std::{collections::HashSet, error::Error, fmt};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Redistribution {
    Allowed,
    Denied,
    Unknown,
}

impl Redistribution {
    /// Only an explicit `unknown` represents unspecified redistribution rights.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "allowed" => Some(Self::Allowed),
            "denied" => Some(Self::Denied),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// Conditions as recorded in a manifest, including metadata beyond the text.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct LicenseTerms {
    pub expression: String,
    pub url: String,
    pub text_sha256: Sha256Digest,
    pub requires_acceptance: bool,
    pub redistribution: Redistribution,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextError {
    Missing,
    DigestMismatch,
    InvalidUtf8,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "missing license text",
            Self::DigestMismatch => "license text does not match its SHA-256",
            Self::InvalidUtf8 => "license text is not valid UTF-8",
        })
    }
}

impl Error for TextError {}

impl LicenseTerms {
    /// Verify the original bytes before decoding a UTF-8 license for display.
    /// The returned text is unchanged. Render it as untrusted plain text.
    /// This check is independent of explicit acceptance and redistribution.
    pub fn verified_utf8_text<'a>(&self, bytes: &'a [u8]) -> Result<&'a str, TextError> {
        if bytes.is_empty() {
            return Err(TextError::Missing);
        }
        if Sha256Digest::from_bytes(bytes) != self.text_sha256 {
            return Err(TextError::DigestMismatch);
        }
        let text = str::from_utf8(bytes).map_err(|_| TextError::InvalidUtf8)?;
        if text.trim().is_empty() {
            return Err(TextError::Missing);
        }
        Ok(text)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Scope {
    Package,
    File(RelativeFile),
}

/// Identity of an approval. The time and lock digest belong to the audit record.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ConsentKey {
    pub user: String,
    pub catalog: String,
    pub package: PackageId,
    pub version: PackageVersion,
    pub variant: VariantId,
    pub scope: Scope,
    pub terms: LicenseTerms,
}

/// Return unmet explicit approvals in plan order, including file-specific terms.
/// Supply verified terms for all packages and files and only explicit approvals.
/// Update diff confirmation and checking the plan has not changed are separate.
pub fn missing_approvals<'a>(
    plan: &'a [ConsentKey],
    approved: &HashSet<ConsentKey>,
) -> Vec<&'a ConsentKey> {
    plan.iter()
        .filter(|item| item.terms.requires_acceptance && !approved.contains(*item))
        .collect()
}
