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
    let too_long = "a".repeat(97);
    for repo in [
        &format!("{too_long}/model"),
        &format!("demo/{too_long}"),
        "demo/café",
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
    let limit = "a".repeat(96);
    for repo in [
        "bert-base-cased",
        "Demo_1/Ja-ASR.v2",
        &format!("{limit}/{limit}"),
    ] {
        let input = format!("{prefix}{repo}{suffix}");
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    }
}

#[test]
fn one_hub_file_at_one_commit_cannot_have_two_digests() {
    let repeated = ASR.replace("cpu/config.json", "cpu/model.onnx");
    let (prefix, suffix) = repeated.rsplit_once(REVISION).unwrap();
    for revision in [REVISION.to_owned(), REVISION.to_ascii_uppercase()] {
        let mut pins = ManifestPins::default();
        let input = format!("{prefix}{revision}{suffix}");
        assert_eq!(
            pins.pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "artifacts",
                field: "sha256".into(),
            })
        );
        assert!(pins.pin(ASR.as_bytes()).is_ok());
    }

    let different_commit = format!("{prefix}{}{suffix}", "a".repeat(40));
    let (prefix, suffix) = repeated.rsplit_once("demo/ja-asr").unwrap();
    let different_repo = format!("{prefix}demo/other{suffix}");
    for input in [different_commit, different_repo] {
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    }
}

#[test]
fn variants_can_share_a_pinned_hub_file_only_with_the_same_digest() {
    let (_, variant) = ASR.split_once("[[variants]]").unwrap();
    let other = variant.replacen("onnx-cpu", "onnx-gpu", 1);
    let shared = format!("{ASR}\n[[variants]]{other}");
    assert!(ManifestPins::default().pin(shared.as_bytes()).is_ok());

    let digest = other
        .lines()
        .find(|line| line.starts_with("sha256 = "))
        .unwrap();
    let changed = shared.replacen(digest, &format!("sha256 = '{}'", "a".repeat(64)), 1);
    assert_eq!(
        ManifestPins::default().pin(changed.as_bytes()),
        Err(PinError::InvalidField {
            section: "artifacts",
            field: "sha256".into(),
        })
    );
}
