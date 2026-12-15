//! Field names and TOML shapes for schema version 1.

use super::PinError;
use crate::{integrity::Sha256Digest, manifest::VariantId};
use std::collections::HashSet;
use toml::{Table, Value};

type Section = fn(&Table) -> Result<(), PinError>;

enum Kind {
    Text,
    Integer,
    PositiveSize,
    VariantName,
    Digest,
    Flag,
    Texts,
    Object(Section),
    Objects(Section),
    HubRevision,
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
            (PositiveSize, Value::Integer(size)) if *size > 0 => {}
            (VariantName, Value::String(id)) if id.parse::<VariantId>().is_ok() => {}
            (Digest, Value::String(hex)) if hex.parse::<Sha256Digest>().is_ok() => {}
            (Texts, Value::Array(items)) if items.iter().all(Value::is_str) => {}
            (Object(validate), Value::Table(child)) => validate(child)?,
            (Objects(validate), Value::Array(items)) => {
                for item in items {
                    validate(item.as_table().ok_or_else(invalid)?)?;
                }
            }
            // Check the full commit ID syntax offline. The source adapter must
            // still verify the requested commit when fetching the file.
            (HubRevision, Value::String(id))
                if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {}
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

    // The schema check above guarantees a string ID on every variant.
    let mut ids = HashSet::new();
    for variant in table["variants"].as_array().expect("validated variants") {
        let id = variant["id"].as_str().expect("validated variant ID");
        if !ids.insert(id) {
            return Err(PinError::InvalidField {
                section: "variants",
                field: "id".into(),
            });
        }
    }
    Ok(())
}

fn package(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "package",
        &[("id", Text), ("version", Text), ("tasks", Texts)],
        &[("languages", Texts)],
    )
}

fn license(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "license",
        &[
            ("expression", Text),
            ("url", Text),
            ("text_sha256", Digest),
            ("requires_acceptance", Flag),
            ("redistribution", Text),
        ],
        &[],
    )
}

fn variant(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "variants",
        &[
            ("id", VariantName),
            ("format", Text),
            ("requirements", Object(requirements)),
            ("artifacts", Objects(artifact)),
        ],
        &[("precision", Text), ("dependencies", Objects(dependency))],
    )
}

fn requirements(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "requirements",
        &[
            ("os", Texts),
            ("arch", Texts),
            ("runtime", Text),
            ("runtime_version", Text),
        ],
        &[
            ("estimated_ram_mib", Integer),
            ("estimated_vram_mib", Integer),
        ],
    )
}

fn artifact(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "artifacts",
        &[
            ("role", Text),
            ("path", Text),
            ("size", PositiveSize),
            ("sha256", Digest),
            ("source", Object(source)),
        ],
        &[("license", Object(license))],
    )
}

fn source(table: &Table) -> Result<(), PinError> {
    let fields: &[_] = match table.get("kind").and_then(Value::as_str) {
        Some("https") => &[("kind", Text), ("url", Text)],
        Some("huggingface") => &[
            ("kind", Text),
            ("repo", Text),
            ("revision", HubRevision),
            ("file", Text),
        ],
        _ => {
            return Err(PinError::InvalidField {
                section: "source",
                field: "kind".into(),
            });
        }
    };
    check(table, "source", fields, &[])
}

fn dependency(table: &Table) -> Result<(), PinError> {
    check(
        table,
        "dependencies",
        &[
            ("role", Text),
            ("id", Text),
            ("version", Text),
            ("variant", VariantName),
        ],
        &[],
    )
}
