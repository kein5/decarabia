//! Field names and TOML shapes for schema version 1.

use super::PinError;
use crate::{
    integrity::Sha256Digest,
    manifest::{PackageId, VariantId},
};
use std::collections::{HashMap, HashSet};
use toml::{Table, Value};

type Section = fn(&Table) -> Result<(), PinError>;

enum Kind {
    Text,
    NonBlankText,
    Integer,
    NonNegativeInteger,
    PositiveSize,
    VariantName,
    PackageName,
    Digest,
    Flag,
    RedistributionStatus,
    NonBlankTexts,
    Object(Section),
    Objects(Section),
    HubRepo,
    HubRevision,
    GitHubRepo,
    GitHubTag,
    GitHubAsset,
    Origin,
    HttpsUrl,
}

use Kind::*;

fn check(
    table: &Table,
    section: &'static str,
    required: &[(&str, Kind)],
    optional: &[(&str, Kind)],
) -> Result<(), PinError> {
    for (key, value) in table {
        let invalid = || PinError::InvalidField {
            section,
            field: key.clone(),
        };
        let (_, kind) = required
            .iter()
            .chain(optional)
            .find(|(name, _)| *name == key)
            .ok_or_else(invalid)?;
        match (kind, value) {
            (Text, Value::String(_)) | (Integer, Value::Integer(_)) | (Flag, Value::Boolean(_)) => {
            }
            (NonBlankText, Value::String(text)) if !text.trim().is_empty() => {}
            (NonNegativeInteger, Value::Integer(n)) if *n >= 0 => {}
            (PositiveSize, Value::Integer(size)) if *size > 0 => {}
            (PackageName, Value::String(id)) if id.parse::<PackageId>().is_ok() => {}
            (VariantName, Value::String(id)) if id.parse::<VariantId>().is_ok() => {}
            (Digest, Value::String(hex)) if hex.parse::<Sha256Digest>().is_ok() => {}
            (RedistributionStatus, Value::String(value))
                if crate::terms::Redistribution::parse(value).is_some() => {}
            (NonBlankTexts, Value::Array(items))
                if items
                    .iter()
                    .all(|item| item.as_str().is_some_and(|text| !text.trim().is_empty())) => {}
            (Object(validate), Value::Table(child)) => validate(child)?,
            (Objects(validate), Value::Array(items)) => {
                for item in items {
                    validate(item.as_table().ok_or_else(invalid)?)?;
                }
            }
            (HubRepo, Value::String(repo)) if is_hub_repo(repo) => {}
            (GitHubRepo, Value::String(repo)) if is_github_repo(repo) => {}
            (GitHubTag, Value::String(tag)) if is_github_tag(tag) => {}
            (GitHubAsset, Value::String(asset)) if is_github_asset(asset) => {}
            // Check the full commit ID syntax offline. The source adapter must
            // still verify the requested commit when fetching the file.
            (Origin, Value::String(value))
                if crate::draft::HashProvenance::parse(value).is_some() => {}
            (HubRevision, Value::String(id))
                if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {}
            (HttpsUrl, Value::String(url)) if has_https_source_shape(url) => {}
            _ => return Err(invalid()),
        }
    }
    for &(name, _) in required {
        if !table.contains_key(name) {
            return Err(PinError::InvalidField {
                section,
                field: name.into(),
            });
        }
    }
    Ok(())
}

pub(super) fn validate_fields(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "manifest",
        &[
            ("schema_version", Integer),
            ("package", Object(package)),
            ("license", Object(license)),
            ("variants", Objects(variant)),
        ],
        &[],
    )?;

    let variants = table["variants"].as_array().expect("validated variants");
    if variants.is_empty() {
        return Err(PinError::InvalidField {
            section: "manifest",
            field: "variants".into(),
        });
    }
    unique_keys(variants, "variants", "id")?;
    let mut sizes = HashMap::new();
    let mut hub_digests = HashMap::new();
    let mut github_digests = HashMap::new();
    for variant in variants {
        if let Some(edges) = variant.get("dependencies").and_then(Value::as_array) {
            unique_keys(edges, "dependencies", "role")?;
        }
        for artifact in variant["artifacts"]
            .as_array()
            .expect("validated artifacts")
        {
            let digest = artifact["sha256"].as_str().expect("validated digest");
            let size = artifact["size"].as_integer().expect("validated size");
            if *sizes.entry(digest).or_insert(size) != size {
                return Err(PinError::InvalidField {
                    section: "artifacts",
                    field: "size".into(),
                });
            }
            let source = &artifact["source"];
            match source["kind"].as_str().expect("validated source kind") {
                "huggingface" => {
                    let repo = source["repo"].as_str().expect("validated repo");
                    let revision = source["revision"].as_str().expect("validated revision");
                    let file = source["file"].as_str().expect("validated file");
                    let key = (repo, revision.to_ascii_lowercase(), file);
                    if *hub_digests.entry(key).or_insert(digest) != digest {
                        return Err(PinError::InvalidField {
                            section: "artifacts",
                            field: "sha256".into(),
                        });
                    }
                }
                "github-release" => {
                    let repo = source["repo"].as_str().expect("validated repo");
                    let tag = source["tag"].as_str().expect("validated tag");
                    let asset = source["asset"].as_str().expect("validated asset");
                    let key = (repo.to_ascii_lowercase(), tag, asset);
                    if *github_digests.entry(key).or_insert(digest) != digest {
                        return Err(PinError::InvalidField {
                            section: "artifacts",
                            field: "sha256".into(),
                        });
                    }
                }
                _ => {}
            }
        }
    }
    reject_unapproved(table)
}

// The schema check guarantees a string key on each entry.
fn unique_keys(items: &[Value], section: &'static str, field: &str) -> Result<(), PinError> {
    let mut seen = HashSet::new();
    for item in items {
        if !seen.insert(item[field].as_str().expect("validated string key")) {
            return Err(PinError::InvalidField {
                section,
                field: field.into(),
            });
        }
    }
    Ok(())
}

fn package(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "package",
        &[("id", Text), ("version", Text), ("tasks", NonBlankTexts)],
        &[("languages", NonBlankTexts), ("hub_tags", NonBlankTexts)],
    )
}

fn license(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "license",
        &[
            ("expression", NonBlankText),
            ("url", HttpsUrl),
            ("text_sha256", Digest),
            ("requires_acceptance", Flag),
            ("redistribution", RedistributionStatus),
        ],
        &[],
    )
}

fn variant(table: &Table) -> Result<(), PinError> {
    use crate::manifest::{ArtifactRoles, RelativeFile, RoleError};

    check(
        table,
        "variants",
        &[
            ("id", VariantName),
            ("format", NonBlankText),
            ("requirements", Object(requirements)),
            ("artifacts", Objects(artifact)),
        ],
        &[
            ("precision", NonBlankText),
            ("dependencies", Objects(dependency)),
        ],
    )?;

    // The shape check above guarantees the array and both string fields.
    let mut files = Vec::new();
    for item in table["artifacts"].as_array().expect("validated artifacts") {
        let role = item["role"].as_str().expect("validated role");
        let path = item["path"].as_str().expect("validated path");
        let path = path
            .parse::<RelativeFile>()
            .map_err(|_| PinError::InvalidField {
                section: "artifacts",
                field: "path".into(),
            })?;
        files.push((role, path));
    }
    ArtifactRoles::new(files.iter().map(|(role, path)| (*role, path))).map_err(|error| {
        PinError::InvalidField {
            section: "artifacts",
            field: if error == RoleError::DuplicatePath {
                "path"
            } else {
                "role"
            }
            .into(),
        }
    })?;
    Ok(())
}

fn requirements(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "requirements",
        &[
            ("os", NonBlankTexts),
            ("arch", NonBlankTexts),
            ("runtime", NonBlankText),
            ("runtime_version", NonBlankText),
        ],
        &[
            ("estimated_ram_mib", NonNegativeInteger),
            ("estimated_vram_mib", NonNegativeInteger),
        ],
    )
}

fn artifact(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "artifacts",
        &[
            ("role", NonBlankText),
            ("path", Text),
            ("size", PositiveSize),
            ("sha256", Digest),
            ("source", Object(source)),
        ],
        &[("license", Object(license)), ("sha256_origin", Origin)],
    )
}

pub(crate) fn is_hub_repo(repo: &str) -> bool {
    let valid_part = |part: &str| {
        (1..=96).contains(&part.len())
            && !part.starts_with(['.', '-'])
            && !part.ends_with(['.', '-'])
            && !part.contains("--")
            && !part.contains("..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    };
    !repo.ends_with(".git")
        && match repo.split_once('/') {
            Some((namespace, name)) => valid_part(namespace) && valid_part(name),
            None => valid_part(repo),
        }
}

fn has_https_source_shape(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = if authority.ends_with(']') {
        (authority, "")
    } else {
        authority.rsplit_once(':').unwrap_or((authority, ""))
    };
    let valid_host = match host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        Some(address) => address.parse::<std::net::Ipv6Addr>().is_ok(),
        None => !host.is_empty() && !host.contains([':', '[', ']']),
    };
    scheme.eq_ignore_ascii_case("https")
        && valid_host
        && (port.is_empty()
            || (port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()))
        && !authority.contains('@')
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
}

pub(crate) fn is_github_repo(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    if name.contains('/') {
        return false;
    }
    let valid_owner = (1..=39).contains(&owner.len())
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !owner.contains("--")
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let valid_name = (1..=100).contains(&name.len())
        && name != "."
        && name != ".."
        && !name.ends_with(".git")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    valid_owner && valid_name
}

pub(crate) fn is_github_tag(tag: &str) -> bool {
    (1..=255).contains(&tag.len())
        && !tag.starts_with('/')
        && !tag.ends_with('/')
        && !tag.contains("..")
        && !tag.contains("//")
        && tag
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'?' | b'#' | b'\\'))
}

fn is_github_asset(asset: &str) -> bool {
    !asset.contains('/') && asset.parse::<crate::manifest::RelativeFile>().is_ok()
}

fn source(table: &Table) -> Result<(), PinError> {
    let fields: &[_] = match table.get("kind").and_then(Value::as_str) {
        Some("https") => &[("kind", Text), ("url", HttpsUrl)],
        Some("huggingface") => &[
            ("kind", Text),
            ("repo", HubRepo),
            ("revision", HubRevision),
            ("file", Text),
        ],
        Some("github-release") => &[
            ("kind", Text),
            ("repo", GitHubRepo),
            ("tag", GitHubTag),
            ("asset", GitHubAsset),
        ],
        _ => {
            return Err(PinError::InvalidField {
                section: "source",
                field: "kind".into(),
            });
        }
    };
    check(table, "source", fields, &[])?;
    if let Some(file) = table.get("file").and_then(Value::as_str) {
        file.parse::<crate::manifest::RelativeFile>()
            .map_err(|_| PinError::InvalidField {
                section: "source",
                field: "file".into(),
            })?;
    }
    Ok(())
}

fn dependency(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "dependencies",
        &[
            ("role", NonBlankText),
            ("id", PackageName),
            ("version", NonBlankText),
            ("variant", VariantName),
        ],
        &[],
    )
}

fn reject_unapproved(table: &Table) -> Result<(), PinError> {
    let invalid = |section, field: &str| PinError::InvalidField {
        section,
        field: field.into(),
    };
    for variant in table["variants"].as_array().expect("validated variants") {
        let format = variant["format"].as_str().expect("validated format").trim();
        let name = format.strip_prefix('.').unwrap_or(format);
        if is_pickle(name) || name.eq_ignore_ascii_case("bin") {
            return Err(invalid("variants", "format"));
        }
        let allow_bin = ["onnx", "safetensors", "gguf"]
            .iter()
            .any(|known| format.eq_ignore_ascii_case(known));
        for artifact in variant["artifacts"]
            .as_array()
            .expect("validated artifacts")
        {
            if blocked_file(
                artifact["path"].as_str().expect("validated path"),
                allow_bin,
            ) {
                return Err(invalid("artifacts", "path"));
            }
            let source = &artifact["source"];
            let (field, blocked) = match source["kind"].as_str().expect("validated source kind") {
                "https" => (
                    "url",
                    blocked_url(source["url"].as_str().expect("validated URL"), allow_bin),
                ),
                "huggingface" => (
                    "file",
                    blocked_file(source["file"].as_str().expect("validated file"), allow_bin),
                ),
                "github-release" => (
                    "asset",
                    blocked_file(
                        source["asset"].as_str().expect("validated asset"),
                        allow_bin,
                    ),
                ),
                _ => return Err(invalid("source", "kind")),
            };
            if blocked {
                return Err(invalid("source", field));
            }
        }
    }
    Ok(())
}

fn is_pickle(format: &str) -> bool {
    ["pkl", "pickle", "pt", "pth", "ckpt"]
        .iter()
        .any(|ext| format.eq_ignore_ascii_case(ext))
}

fn blocked_file(path: &str, allow_bin: bool) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| is_pickle(ext) || (!allow_bin && ext.eq_ignore_ascii_case("bin")))
}

fn blocked_url(url: &str, allow_bin: bool) -> bool {
    let base = url.split(['?', '#']).next().unwrap_or_default();
    let Some((_, path)) = base
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
    else {
        return false;
    };
    let name = path.rsplit('/').next().unwrap_or_default();
    if !name.contains('%') {
        return blocked_file(name, allow_bin);
    }
    let mut decoded = Vec::with_capacity(name.len());
    let mut bytes = name.as_bytes();
    while let Some((&byte, rest)) = bytes.split_first() {
        if byte == b'%'
            && let [hi, lo, tail @ ..] = rest
            && let Some(high) = char::from(*hi).to_digit(16)
            && let Some(low) = char::from(*lo).to_digit(16)
        {
            decoded.push((high * 16 + low) as u8);
            bytes = tail;
        } else {
            decoded.push(byte);
            bytes = rest;
        }
    }
    blocked_file(&String::from_utf8_lossy(&decoded), allow_bin)
}
