//! Match existing approvals against the terms of a fixed installation plan.

use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, PackageVersion, RelativeFile, VariantId},
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Redistribution {
    Allowed,
    Denied,
    Unknown,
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
