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
