use decarabia::{
    catalog::{ManifestPins, PinError},
    integrity::Sha256Digest,
};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");

#[test]
fn pins_original_bytes_even_when_parsed_toml_is_identical() {
    let mut pins = ManifestPins::default();
    let digest = Sha256Digest::from_bytes(ASR.as_bytes());
    let id = "demo/ja-asr".parse().unwrap();
    let version = "1.2.0".parse().unwrap();
    assert_eq!(pins.get(&id, &version), None);
    for _ in 0..2 {
        assert_eq!(pins.pin(ASR.as_bytes()), Ok(&digest));
    }
    for changed in [
        format!("{ASR}\n"),
        ASR.replace('\n', "\r\n"),
        ASR.replace("fp32", "fp16"),
    ] {
        assert_eq!(
            pins.pin(changed.as_bytes()),
            Err(PinError::Changed {
                id: id.clone(),
                version: version.clone()
            })
        );
        assert_eq!(pins.get(&id, &version), Some(&digest));
    }
    for other in [
        ASR.replace("1.2.0", "1.2.1"),
        ASR.replace("demo/ja-asr", "demo/other"),
    ] {
        assert!(pins.pin(other.as_bytes()).is_ok());
    }
}

#[test]
fn pin_batch_preserves_sibling_versions_and_accepts_repeats() {
    let mut pins = ManifestPins::default();
    let id = "demo/ja-asr".parse().unwrap();
    let next = ASR.replace("1.2.0", "1.2.1");
    let latest = ASR.replace("1.2.0", "1.2.2");
    pins.pin(ASR.as_bytes()).unwrap();
    let batch = [next.as_bytes(), latest.as_bytes(), next.as_bytes()];
    for _ in 0..2 {
        assert_eq!(pins.pin_batch(batch), Ok(()));
    }
    for (version, manifest) in [("1.2.0", ASR), ("1.2.1", &next), ("1.2.2", &latest)] {
        assert_eq!(
            pins.get(&id, &version.parse().unwrap()),
            Some(&Sha256Digest::from_bytes(manifest.as_bytes()))
        );
    }
}

#[test]
fn malformed_manifest_leaves_earlier_releases_unpinned() {
    let mut pins = ManifestPins::default();
    assert_eq!(
        pins.pin_batch([ASR.as_bytes(), b"["]),
        Err(PinError::InvalidToml)
    );
    assert_eq!(
        pins.get(&"demo/ja-asr".parse().unwrap(), &"1.2.0".parse().unwrap()),
        None
    );
}

#[test]
fn pin_batch_rejects_conflicts_within_the_batch_or_with_existing_pins() {
    let logmel = include_str!("fixtures/demo/catalog/logmel.toml");
    let changed = format!("{logmel}\n");
    let id = "demo/logmel".parse().unwrap();
    let version = "1.0.3".parse().unwrap();
    let mut pins = ManifestPins::default();
    assert_eq!(pins.get(&id, &version), None);
    let conflict = Err(PinError::Changed {
        id: id.clone(),
        version: version.clone(),
    });
    assert_eq!(
        pins.pin_batch([ASR.as_bytes(), logmel.as_bytes(), changed.as_bytes()]),
        conflict
    );
    assert_eq!(pins.get(&id, &version), None);
    let asr = "demo/ja-asr".parse().unwrap();
    let asr_version = "1.2.0".parse().unwrap();
    assert_eq!(pins.get(&asr, &asr_version), None);

    pins.pin(logmel.as_bytes()).unwrap();
    assert_eq!(
        pins.pin_batch([ASR.as_bytes(), changed.as_bytes()]),
        conflict
    );
    assert_eq!(pins.get(&asr, &asr_version), None);
    assert_eq!(
        pins.get(&id, &version),
        Some(&Sha256Digest::from_bytes(logmel.as_bytes()))
    );
}

#[test]
fn pinned_releases_pair_each_version_with_its_original_digest_in_numeric_order() {
    let mut pins = ManifestPins::default();
    let id = "demo/ja-asr".parse().unwrap();
    assert_eq!(pins.pinned_releases(&id).next(), None);

    let middle = ASR.replace("1.2.0", "1.9.0");
    let newer = ASR.replace("1.2.0", "1.10.0");
    let other = ASR.replace("demo/ja-asr", "demo/other");
    for input in [newer.as_str(), &other, ASR, &middle, ASR] {
        pins.pin(input.as_bytes()).unwrap();
    }

    let mut releases = pins.pinned_releases(&id);
    for (release, version, source) in [
        (releases.next(), "1.2.0", ASR),
        (releases.next_back(), "1.10.0", &newer),
        (releases.next(), "1.9.0", &middle),
    ] {
        let (actual, digest) = release.unwrap();
        assert_eq!(actual.to_string(), version);
        assert_eq!(digest, &Sha256Digest::from_bytes(source.as_bytes()));
    }
    assert_eq!(releases.next(), None);
}

#[test]
fn invalid_input_does_not_claim_the_release() {
    let mut pins = ManifestPins::default();
    for (input, error) in [
        ("[", PinError::InvalidToml),
        ("schema_version = '1'", PinError::UnsupportedSchema),
        ("schema_version = 2", PinError::UnsupportedSchema),
        (
            "schema_version = 1\npackage.id = 'bad'",
            PinError::InvalidPackageId,
        ),
        (
            "schema_version = 1\npackage.id = 'demo/ja-asr'\npackage.version = '1.2.0+build'",
            PinError::InvalidVersion,
        ),
    ] {
        assert_eq!(pins.pin(input.as_bytes()), Err(error));
    }
    assert_eq!(pins.pin(&[0xff]), Err(PinError::InvalidToml));
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn unexpected_fields_never_claim_a_release() {
    for header in [
        "schema_version = 1",
        "[package]",
        "[license]",
        "[[variants]]",
        "[variants.requirements]",
        "[[variants.artifacts]]",
        "[variants.artifacts.source]",
        "[[variants.dependencies]]",
    ] {
        let mut pins = ManifestPins::default();
        let changed = ASR.replacen(header, &format!("{header}\nprecison = 'fp32'"), 1);
        assert!(
            matches!(pins.pin(changed.as_bytes()), Err(PinError::InvalidField { field, .. }) if field == "precison"),
            "{header}"
        );
        assert!(pins.pin(ASR.as_bytes()).is_ok());
    }
}

#[test]
fn validates_nested_tables_and_source_specific_fields() {
    let https = include_str!("fixtures/demo/catalog/logmel.toml");
    let (_, terms) = https.split_once("[license]").unwrap();
    let (license, _) = terms.split_once("[[variants]]").unwrap();
    let extra_license = format!("{https}\n[variants.artifacts.license]{license}");
    let valid = extra_license.replace("estimated_ram_mib = 32", "estimated_vram_mib = 64");
    assert!(ManifestPins::default().pin(valid.as_bytes()).is_ok());
    for invalid in [
        format!("{valid}\nhook = 'unexpected'"),
        format!("{https}\nrevision = 'main'"),
        ASR.replace("cpu/config.json\"", "cpu/config.json\"\nurl = 'unexpected'"),
        ASR.replace("huggingface", "other"),
        ASR.replace("tasks = [\"asr\"]", "tasks = ['asr', {extra = 1}]"),
        ASR.replace("precision = \"fp32\"", "precision = {extra = 1}"),
    ] {
        assert!(matches!(
            ManifestPins::default().pin(invalid.as_bytes()),
            Err(PinError::InvalidField { .. })
        ));
    }
}

#[test]
fn missing_fields_never_claim_a_release() {
    let https = include_str!("fixtures/demo/catalog/logmel.toml");
    for (original, section, line) in [
        (ASR, "package", "tasks ="),
        (ASR, "license", "requires_acceptance ="),
        (ASR, "variants", "format ="),
        (ASR, "requirements", "runtime_version ="),
        (ASR, "artifacts", "sha256 ="),
        (ASR, "source", "revision ="),
        (ASR, "dependencies", "variant ="),
        (https, "source", "url = \"https://example.org/logmel/1."),
    ] {
        let mut pins = ManifestPins::default();
        let missing = original.lines().find(|l| l.starts_with(line)).unwrap();
        let changed = original.replacen(missing, "", 1);
        assert_eq!(
            pins.pin(changed.as_bytes()),
            Err(PinError::InvalidField {
                section,
                field: line.split_once(' ').unwrap().0.into(),
            })
        );
        assert!(pins.pin(original.as_bytes()).is_ok());
    }
}

#[test]
fn requires_package_terms_and_complete_optional_file_terms() {
    let https = include_str!("fixtures/demo/catalog/logmel.toml");
    let minimal = https
        .replace("precision = \"fp32\"", "")
        .replace("estimated_ram_mib = 32", "");
    assert!(ManifestPins::default().pin(minimal.as_bytes()).is_ok());
    let (prefix, rest) = minimal.split_once("[license]").unwrap();
    let (_, variants) = rest.split_once("[[variants]]").unwrap();
    let missing = format!("{prefix}[[variants]]{variants}");
    let incomplete = format!("{minimal}\n[variants.artifacts.license]\nexpression = 'MIT'");
    for (input, section, field) in [
        (missing, "manifest", "license"),
        (incomplete, "license", "url"),
    ] {
        assert_eq!(
            ManifestPins::default().pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section,
                field: field.into()
            })
        );
    }
}

#[test]
fn an_empty_variant_list_cannot_claim_a_release() {
    let (header, _) = ASR.split_once("[[variants]]").unwrap();
    let input = format!("variants = []\n{header}");
    let mut pins = ManifestPins::default();
    assert_eq!(
        pins.pin(input.as_bytes()),
        Err(PinError::InvalidField {
            section: "manifest",
            field: "variants".into(),
        })
    );
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn a_variant_can_have_no_dependencies() {
    let leaf = include_str!("fixtures/demo/catalog/logmel.toml");
    let input = leaf.replace("[[variants]]", "[[variants]]\ndependencies = []");
    assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
}

#[test]
fn variant_ids_must_be_valid_and_unique_within_each_package() {
    let logmel = include_str!("fixtures/demo/catalog/logmel.toml");
    let (_, variant) = logmel.split_once("[[variants]]").unwrap();
    let mut pins = ManifestPins::default();
    for id in ["onnx-cpu", "GPU", "bad/id", ""] {
        let second = variant.replace("onnx-cpu", id);
        let input = format!("{logmel}\n[[variants]]{second}");
        assert_eq!(
            pins.pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "variants",
                field: "id".into()
            }),
            "{id:?}"
        );
    }
    let second = variant.replace("onnx-cpu", "onnx-gpu");
    let valid = format!("{logmel}\n[[variants]]{second}");
    assert!(pins.pin(valid.as_bytes()).is_ok());
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn dependency_variant_must_be_a_valid_reference() {
    let invalid = ASR.replace("variant = \"onnx-cpu\"", "variant = 'bad/id'");
    let mut pins = ManifestPins::default();
    assert_eq!(
        pins.pin(invalid.as_bytes()),
        Err(PinError::InvalidField {
            section: "dependencies",
            field: "variant".into()
        })
    );
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn blank_license_fields_never_claim_a_release() {
    let original = include_str!("fixtures/demo/catalog/logmel.toml");
    let (_, rest) = original.split_once("[license]").unwrap();
    let (license, _) = rest.split_once("[[variants]]").unwrap();
    for (field, value) in [
        ("expression", "LicenseRef-Demo-Frontend"),
        ("url", "https://example.org/logmel/LICENSE"),
    ] {
        for blank in ["", "  ", "\u{3000}"] {
            let invalid = license.replace(value, blank);
            for input in [
                original.replace(license, &invalid),
                format!("{original}\n[variants.artifacts.license]{invalid}"),
            ] {
                let mut pins = ManifestPins::default();
                assert_eq!(
                    pins.pin(input.as_bytes()),
                    Err(PinError::InvalidField {
                        section: "license",
                        field: field.into(),
                    })
                );
                assert!(pins.pin(original.as_bytes()).is_ok());
            }
        }
    }
}

#[test]
fn blank_source_locations_never_claim_a_release() {
    let https = include_str!("fixtures/demo/catalog/logmel.toml");
    for (manifest, field, location) in [
        (ASR, "repo", "demo/ja-asr"),
        (
            https,
            "url",
            "https://example.org/logmel/1.0.3/frontend.onnx",
        ),
    ] {
        let (prefix, suffix) = manifest.rsplit_once(location).unwrap();
        for blank in ["", "  ", "\u{3000}"] {
            let mut pins = ManifestPins::default();
            let invalid = format!("{prefix}{blank}{suffix}");
            assert_eq!(
                pins.pin(invalid.as_bytes()),
                Err(PinError::InvalidField {
                    section: "source",
                    field: field.into(),
                }),
                "{field} = {blank:?}"
            );
            assert!(pins.pin(manifest.as_bytes()).is_ok());
        }
    }
}
