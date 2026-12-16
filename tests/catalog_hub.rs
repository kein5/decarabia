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

#[test]
fn rejects_malformed_repository_ids_on_later_artifacts() {
    let (prefix, suffix) = ASR.rsplit_once("demo/ja-asr").unwrap();
    for repo in [
        "https://huggingface.co/demo/ja-asr",
        "datasets/demo/ja-asr",
        "/ja-asr",
        "demo/",
        "demo/..",
        "demo/ja asr",
        "demo/ja-asr@main",
        "demo/ja-asr?rev=main",
        "demo/.hidden",
        "demo/model-",
        "demo/foo--bar",
        "demo/foo..bar",
        "demo/model.git",
    ] {
        let mut pins = ManifestPins::default();
        let input = format!("{prefix}{repo}{suffix}");
        assert_eq!(
            pins.pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "repo".into(),
            }),
            "{repo:?}"
        );
        assert!(pins.pin(ASR.as_bytes()).is_ok());
    }
}

#[test]
fn accepts_bare_and_namespaced_hub_repository_ids() {
    let (prefix, suffix) = ASR.rsplit_once("demo/ja-asr").unwrap();
    for repo in ["bert-base-cased", "Demo_1/Ja-ASR.v2"] {
        let input = format!("{prefix}{repo}{suffix}");
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    }
}

#[test]
fn hub_name_and_namespace_each_allow_up_to_96_ascii_characters() {
    let (prefix, suffix) = ASR.rsplit_once("demo/ja-asr").unwrap();
    let limit = "a".repeat(96);
    let input = format!("{prefix}{limit}/{limit}{suffix}");
    assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    for repo in [format!("{limit}x/model"), format!("demo/{limit}x")] {
        let input = format!("{prefix}{repo}{suffix}");
        assert_eq!(
            ManifestPins::default().pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "repo".into(),
            })
        );
    }
}
