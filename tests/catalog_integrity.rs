use decarabia::catalog::{ManifestPins, PinError};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");

fn rejects(input: &str, section: &'static str, field: &str) {
    let mut pins = ManifestPins::default();
    assert_eq!(
        pins.pin(input.as_bytes()),
        Err(PinError::InvalidField {
            section,
            field: field.into()
        })
    );
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn artifact_and_dependency_roles_must_not_be_blank() {
    for (section, role) in [("artifacts", "config"), ("dependencies", "frontend")] {
        for blank in ["", "  ", "\u{3000}"] {
            rejects(
                &ASR.replace(&format!("role = \"{role}\""), &format!("role = '{blank}'")),
                section,
                "role",
            );
        }
    }
}

#[test]
fn artifact_size_must_be_a_positive_integer() {
    for size in ["0", "-1", "1.0", "'1'"] {
        rejects(
            &ASR.replacen("size = 22", &format!("size = {size}"), 1),
            "artifacts",
            "size",
        );
    }
    for size in ["1", "9223372036854775807"] {
        let input = ASR.replace("size = 22", &format!("size = {size}"));
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    }
}

#[test]
fn validates_every_artifact_and_license_digest_before_pinning() {
    let (_, terms) = include_str!("fixtures/demo/catalog/logmel.toml")
        .split_once("[license]")
        .unwrap();
    let (license, _) = terms.split_once("[[variants]]").unwrap();
    let with_file_terms = ASR.replace(
        "[[variants.dependencies]]",
        &format!("[variants.artifacts.license]{license}[[variants.dependencies]]"),
    );
    assert!(
        ManifestPins::default()
            .pin(with_file_terms.as_bytes())
            .is_ok()
    );
    for line in with_file_terms
        .lines()
        .filter(|line| line.starts_with("sha256 = ") || line.starts_with("text_sha256 = "))
    {
        let (field, _) = line.split_once(" = ").unwrap();
        let section = if field == "sha256" {
            "artifacts"
        } else {
            "license"
        };
        for bad in ["A".repeat(64), "f".repeat(63), "g".repeat(64)] {
            rejects(
                &with_file_terms.replacen(line, &format!("{field} = '{bad}'"), 1),
                section,
                field,
            );
        }
    }
}

#[test]
fn compatibility_fields_must_not_be_blank() {
    for (section, field) in [
        ("variants", "format"),
        ("requirements", "runtime"),
        ("requirements", "runtime_version"),
    ] {
        let prefix = format!("{field} = ");
        let line = ASR.lines().find(|line| line.starts_with(&prefix)).unwrap();
        for blank in ["", "  ", "\u{3000}"] {
            rejects(
                &ASR.replace(line, &format!("{prefix}'{blank}'")),
                section,
                field,
            );
        }
    }
}

#[test]
fn memory_estimates_must_be_nonnegative_integers() {
    for field in ["estimated_ram_mib", "estimated_vram_mib"] {
        let manifest =
            |value: &str| ASR.replace("estimated_ram_mib = 512", &format!("{field} = {value}"));
        for invalid in ["-1", "0.5", "'1'"] {
            rejects(&manifest(invalid), "requirements", field);
        }
        for valid in ["0", "1"] {
            assert!(
                ManifestPins::default()
                    .pin(manifest(valid).as_bytes())
                    .is_ok()
            );
        }
    }
}

#[test]
fn rejects_declared_pickle_formats_even_with_onnx_filenames() {
    let manifest = |format: &str| ASR.replace("format = \"onnx\"", &format!("format = '{format}'"));
    for format in [
        "pickle",
        "PKL",
        " PiCkLe ",
        "　pkl　",
        " PTH ",
        "pt",
        "ckpt",
    ] {
        rejects(&manifest(format), "variants", "format");
    }
    assert!(
        ManifestPins::default()
            .pin(manifest("custom").as_bytes())
            .is_ok()
    );
}

#[test]
fn one_digest_must_have_one_size_within_a_variant() {
    let mut digests = ASR.lines().filter(|line| line.starts_with("sha256 = "));
    let first = digests.next().unwrap();
    let second = digests.next().unwrap();
    let shared = ASR.replace(second, first);
    assert!(ManifestPins::default().pin(shared.as_bytes()).is_ok());
    rejects(
        &shared.replacen("size = 22", "size = 23", 1),
        "artifacts",
        "size",
    );
}

#[test]
fn one_digest_must_have_one_size_across_variants() {
    let (_, variant) = ASR.split_once("[[variants]]").unwrap();
    let other = variant.replacen("onnx-cpu", "onnx-gpu", 1);
    let shared = format!("{ASR}\n[[variants]]{other}");
    assert!(ManifestPins::default().pin(shared.as_bytes()).is_ok());
    rejects(
        &shared.replacen("size = 22", "size = 23", 1),
        "artifacts",
        "size",
    );
}

#[test]
fn platform_alternatives_must_have_names() {
    for (field, options) in [("os", r#"["linux", "windows"]"#), ("arch", r#"["x86_64"]"#)] {
        for invalid in ["['']", "['custom', '  ']", "['　']", "['custom', 1]"] {
            rejects(&ASR.replace(options, invalid), "requirements", field);
        }
        for valid in ["[]", "['custom', 'other']"] {
            let input = ASR.replace(options, valid);
            assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
        }
    }
}

#[test]
fn task_and_language_entries_must_have_names() {
    for (field, original) in [("tasks", r#"["asr"]"#), ("languages", r#"["ja"]"#)] {
        for invalid in ["['']", "['custom', '  ']", "['　']"] {
            rejects(&ASR.replace(original, invalid), "package", field);
        }
        let empty = ASR.replace(original, "[]");
        assert!(ManifestPins::default().pin(empty.as_bytes()).is_ok());
    }
}

#[test]
fn hub_tags_allow_empty_lists_but_require_nonblank_entries() {
    let manifest = |tags: &str| ASR.replace("[package]", &format!("[package]\nhub_tags = {tags}"));
    for tags in ["[]", "['asr', 'ja']"] {
        assert!(
            ManifestPins::default()
                .pin(manifest(tags).as_bytes())
                .is_ok()
        );
    }
    for tags in ["['']", "['asr', '  ']", "['　']", "[1]"] {
        rejects(&manifest(tags), "package", "hub_tags");
    }
}

#[test]
fn optional_precision_must_be_nonblank_when_present() {
    for blank in ["", "  ", "　"] {
        rejects(&ASR.replace("fp32", blank), "variants", "precision");
    }
}
