use decarabia::catalog::{ManifestPins, PinError};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");
const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn rejects_mutable_or_malformed_revisions_even_on_later_artifacts() {
    let (prefix, suffix) = ASR.rsplit_once(REVISION).unwrap();
    for revision in [
        "main",
        "v1.2.0",
        "refs/heads/main",
        "",
        &REVISION[..7],
        &REVISION[..39],
        &format!("{REVISION}0"),
        &format!("{}g", &REVISION[..39]),
        &format!("{} ", &REVISION[..39]),
    ] {
        let mut pins = ManifestPins::default();
        let input = format!("{prefix}{revision}{suffix}");
        assert_eq!(
            pins.pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "revision".into(),
            }),
            "{revision:?}"
        );
        assert!(pins.pin(ASR.as_bytes()).is_ok());
    }
}

#[test]
fn accepts_full_hex_revisions_and_keeps_the_original_spelling_pinned() {
    let mut pins = ManifestPins::default();
    let upper = ASR.replace(REVISION, &REVISION.to_ascii_uppercase());
    assert!(pins.pin(upper.as_bytes()).is_ok());
    assert!(matches!(
        pins.pin(ASR.as_bytes()),
        Err(PinError::Changed { .. })
    ));
}
