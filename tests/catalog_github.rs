use decarabia::{
    catalog::{ManifestPins, PinError},
    draft::{self, Candidate, HashProvenance},
    integrity::Sha256Digest,
};
use std::collections::BTreeMap;

const BASE: &str = r#"
schema_version = 1

[package]
id = "demo/gh-asr"
version = "1.0.0"
tasks = ["asr"]

[license]
expression = "LicenseRef-Unknown"
url = "https://github.com/demo-org/gh-asr/releases/tag/v1.0.0"
text_sha256 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
requires_acceptance = true
redistribution = "unknown"

[[variants]]
id = "selected"
format = "onnx"

[variants.requirements]
os = ["linux", "windows"]
arch = ["x86_64"]
runtime = "onnxruntime"
runtime_version = "=1.18.0"

[[variants.artifacts]]
role = "weights"
path = "model.onnx"
size = 128
sha256 = "1111111111111111111111111111111111111111111111111111111111111111"
sha256_origin = "source-api"

[variants.artifacts.source]
kind = "github-release"
repo = "demo-org/gh-asr"
tag = "v1.0.0"
asset = "model.onnx"
"#;

#[test]
fn accepts_valid_github_release_source_and_three_tier_provenance() {
    for origin in [
        "source-guaranteed",
        "source-api",
        "hub-api",
        "first-download",
    ] {
        let input = BASE.replace("source-api", origin);
        assert!(
            ManifestPins::default().pin(input.as_bytes()).is_ok(),
            "origin={origin}"
        );
    }

    assert_eq!(
        HashProvenance::parse("source-guaranteed"),
        Some(HashProvenance::SourceGuaranteed)
    );
    assert_eq!(
        HashProvenance::parse("source-api"),
        Some(HashProvenance::SourceApi)
    );
    assert_eq!(
        HashProvenance::parse("hub-api"),
        Some(HashProvenance::SourceApi)
    );
    assert_eq!(
        HashProvenance::parse("first-download"),
        Some(HashProvenance::ComputedOnDownload)
    );
    assert_eq!(HashProvenance::parse("etag"), None);

    let invalid_origin = BASE.replace("source-api", "etag");
    assert_eq!(
        ManifestPins::default().pin(invalid_origin.as_bytes()),
        Err(PinError::InvalidField {
            section: "artifacts",
            field: "sha256_origin".into(),
        })
    );
}

#[test]
fn rejects_malformed_github_repo_tag_and_asset() {
    for repo in [
        "bare-name",
        "a/b/c",
        "-bad/repo",
        "bad-/repo",
        "bad--owner/repo",
        "owner/repo.git",
        "owner/..",
        "https://github.com/owner/repo",
    ] {
        let input = BASE.replace("demo-org/gh-asr", repo);
        assert_eq!(
            ManifestPins::default().pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "repo".into(),
            }),
            "repo={repo:?}"
        );
    }

    for tag in ["", "v1 0", "v1?foo=1", "v1#frag", "../v1", "/v1", "v1/"] {
        let input = BASE.replace("tag = \"v1.0.0\"", &format!("tag = \"{tag}\""));
        assert_eq!(
            ManifestPins::default().pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "tag".into(),
            }),
            "tag={tag:?}"
        );
    }

    for asset in [
        "sub/model.onnx",
        "model.pkl",
        "model.PICKLE",
        "model.pth",
        "model.PT",
        "model.ckpt",
        "../model.onnx",
    ] {
        let input = BASE.replace("asset = \"model.onnx\"", &format!("asset = \"{asset}\""));
        assert_eq!(
            ManifestPins::default().pin(input.as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "asset".into(),
            }),
            "asset={asset:?}"
        );
    }
}

#[test]
fn one_github_release_asset_cannot_have_two_digests() {
    let duplicate = format!(
        "{BASE}
[[variants.artifacts]]
role = \"support\"
path = \"copy.onnx\"
size = 128
sha256 = \"2222222222222222222222222222222222222222222222222222222222222222\"
sha256_origin = \"source-api\"

[variants.artifacts.source]
kind = \"github-release\"
repo = \"Demo-Org/GH-ASR\"
tag = \"v1.0.0\"
asset = \"model.onnx\"
"
    );
    assert_eq!(
        ManifestPins::default().pin(duplicate.as_bytes()),
        Err(PinError::InvalidField {
            section: "artifacts",
            field: "sha256".into(),
        })
    );
}

#[test]
fn explicit_selection_stops_when_omitted_and_rejects_excluded_files() {
    let files = vec![
        Candidate {
            path: "model.onnx".into(),
            size: 128,
            expected: Some(Sha256Digest::from_bytes(b"a")),
        },
        Candidate {
            path: "config.json".into(),
            size: 16,
            expected: None,
        },
        Candidate {
            path: "weights.pth".into(),
            size: 64,
            expected: None,
        },
    ];

    assert!(draft::select_explicit(&files, &BTreeMap::new()).is_err());

    let mut only_support = BTreeMap::new();
    only_support.insert("config.json".into(), "support".into());
    assert!(draft::select_explicit(&files, &only_support).is_err());

    let mut pickle = BTreeMap::new();
    pickle.insert("weights.pth".into(), "weights".into());
    assert!(draft::select_explicit(&files, &pickle).is_err());

    let mut valid = BTreeMap::new();
    valid.insert("model.onnx".into(), "weights".into());
    valid.insert("config.json".into(), "support".into());
    let chosen = draft::select_explicit(&files, &valid).unwrap();
    assert_eq!(chosen.len(), 2);
}

#[test]
fn bin_release_asset_requires_a_recognized_variant_format() {
    let input = BASE.replace("asset = \"model.onnx\"", "asset = \"model.Bin\"");
    assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    let other = input.replace("format = \"onnx\"", "format = \"custom\"");
    assert_eq!(
        ManifestPins::default().pin(other.as_bytes()),
        Err(PinError::InvalidField {
            section: "source",
            field: "asset".into()
        })
    );
}
