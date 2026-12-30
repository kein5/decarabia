use decarabia::draft::{self, Candidate};
use std::collections::BTreeMap;

fn candidate(path: &str) -> Candidate {
    Candidate {
        path: path.into(),
        size: 64,
        expected: None,
    }
}

fn assert_mentions_supported_formats(message: &str) {
    let lower = message.to_ascii_lowercase();
    for format in ["safetensors", "onnx", "gguf"] {
        assert!(
            lower.contains(format),
            "expected supported format `{format}` in: {message}"
        );
    }
}

#[test]
fn select_explains_pickle_only_repos_and_required_formats() {
    for pickle in [
        "model.pth",
        "weights.pt",
        "model.pkl",
        "model.pickle",
        "weights.ckpt",
        "checkpoint.pth.tar",
        "model.pkl.gz",
        "model.pth.tgz",
        "model.PT.ZST",
    ] {
        let files = [candidate(pickle), candidate("config.json")];
        let err = draft::select(&files, &BTreeMap::new()).unwrap_err();
        let lower = err.to_ascii_lowercase();
        assert!(
            lower.contains("pickle"),
            "expected pickle reason for {pickle}, got: {err}"
        );
        assert_mentions_supported_formats(err);
        assert!(
            !lower.contains("select supported weights explicitly"),
            "misleading selection prompt for {pickle}: {err}"
        );
    }
}

#[test]
fn select_explains_missing_supported_weights_without_blaming_pickle() {
    for excluded in ["pytorch_model.bin", "runs.pkl/vocab.gz", "model.pth.json"] {
        let files = [candidate(excluded), candidate("config.json")];
        let err = draft::select(&files, &BTreeMap::new()).unwrap_err();
        let lower = err.to_ascii_lowercase();
        assert!(
            !lower.contains("pickle"),
            "unexpected pickle reason for {excluded}: {err}"
        );
        assert_mentions_supported_formats(err);
        assert!(
            !lower.contains("select supported weights explicitly"),
            "misleading selection prompt for {excluded}: {err}"
        );
    }
}

#[test]
fn explicit_selection_of_pickle_file_explains_rejection() {
    let files = [
        candidate("model.onnx"),
        candidate("config.json"),
        candidate("model.pth"),
        candidate("checkpoint.pth.tar"),
    ];
    for pickle in ["model.pth", "checkpoint.pth.tar"] {
        let roles = BTreeMap::from([(pickle.into(), "weights".into())]);
        for err in [
            draft::select(&files, &roles).unwrap_err(),
            draft::select_explicit(&files, &roles).unwrap_err(),
        ] {
            let lower = err.to_ascii_lowercase();
            assert!(
                lower.contains("pickle"),
                "expected pickle reason for {pickle}, got: {err}"
            );
            assert_mentions_supported_formats(err);
        }
    }
}

#[test]
fn select_explicit_explains_pickle_only_release() {
    let files = [candidate("weights.pth"), candidate("config.json")];
    let only_support = BTreeMap::from([("config.json".into(), "support".into())]);
    for roles in [BTreeMap::new(), only_support] {
        let err = draft::select_explicit(&files, &roles).unwrap_err();
        let lower = err.to_ascii_lowercase();
        assert!(lower.contains("pickle"), "expected pickle reason: {err}");
        assert_mentions_supported_formats(err);
    }
}

#[test]
fn supported_weight_selection_prompts_stay_unchanged() {
    let multiple = [
        candidate("a.onnx"),
        candidate("b.onnx"),
        candidate("config.json"),
    ];
    assert_eq!(
        draft::select(&multiple, &BTreeMap::new()).unwrap_err(),
        "select supported weights explicitly"
    );

    let single = [candidate("model.onnx"), candidate("config.json")];
    assert_eq!(
        draft::select_explicit(&single, &BTreeMap::new()).unwrap_err(),
        "explicit file selection required: pass --file ASSET=ROLE"
    );
    let only_support = BTreeMap::from([("config.json".into(), "support".into())]);
    assert_eq!(
        draft::select_explicit(&single, &only_support).unwrap_err(),
        "select supported weights explicitly"
    );
}

#[cfg(feature = "hub")]
#[test]
fn hub_inventory_summary_reports_pickle_only_reason_only_when_no_supported_weights() {
    use decarabia::hub::Inventory;

    let pickle_only = Inventory {
        repo: "demo/repo".into(),
        revision: "0".repeat(40),
        gated: false,
        private: false,
        files: vec![candidate("config.json"), candidate("checkpoint.pth.tar")],
        tags: vec![],
        task: None,
        languages: vec![],
        license: None,
    };
    let summary = pickle_only.summary();
    assert!(
        summary.to_ascii_lowercase().contains("pickle"),
        "expected pickle reason in summary:\n{summary}"
    );
    assert_mentions_supported_formats(&summary);

    let supported = Inventory {
        files: vec![
            candidate("config.json"),
            candidate("model.onnx"),
            candidate("model.pth"),
        ],
        ..pickle_only
    };
    let supported_summary = supported.summary();
    assert!(
        !supported_summary.to_ascii_lowercase().contains("pickle"),
        "unexpected pickle warning when supported weights exist:\n{supported_summary}"
    );
}

#[cfg(feature = "hub")]
#[test]
fn github_release_summary_reports_pickle_only_reason_only_when_no_supported_weights() {
    use decarabia::github::{ReleaseAsset, ReleaseInventory};

    let pickle_only = ReleaseInventory {
        repo: "demo/repo".into(),
        tag: "v1.0.0".into(),
        html_url: "https://github.com/demo/repo/releases/tag/v1.0.0".into(),
        prerelease: false,
        assets: vec![
            ReleaseAsset {
                id: 1,
                name: "config.json".into(),
                size: 16,
                digest: None,
            },
            ReleaseAsset {
                id: 2,
                name: "model.pkl.gz".into(),
                size: 64,
                digest: None,
            },
        ],
    };
    let summary = pickle_only.summary();
    assert!(
        summary.to_ascii_lowercase().contains("pickle"),
        "expected pickle reason in summary:\n{summary}"
    );
    assert_mentions_supported_formats(&summary);

    let supported = ReleaseInventory {
        assets: vec![
            ReleaseAsset {
                id: 1,
                name: "model.safetensors".into(),
                size: 64,
                digest: None,
            },
            ReleaseAsset {
                id: 2,
                name: "model.pkl.gz".into(),
                size: 64,
                digest: None,
            },
        ],
        ..pickle_only
    };
    let supported_summary = supported.summary();
    assert!(
        !supported_summary.to_ascii_lowercase().contains("pickle"),
        "unexpected pickle warning when supported weights exist:\n{supported_summary}"
    );
}

#[test]
fn select_explicit_explains_bin_only_release_without_blaming_pickle() {
    let files = [candidate("pytorch_model.bin"), candidate("config.json")];
    let only_support = BTreeMap::from([("config.json".into(), "support".into())]);
    for roles in [BTreeMap::new(), only_support] {
        let err = draft::select_explicit(&files, &roles).unwrap_err();
        let lower = err.to_ascii_lowercase();
        assert!(!lower.contains("pickle"), "unexpected pickle reason: {err}");
        assert_mentions_supported_formats(err);
    }
}

#[cfg(feature = "hub")]
#[test]
fn summaries_report_missing_supported_weights_for_bin_only_inventories() {
    use decarabia::{
        github::{ReleaseAsset, ReleaseInventory},
        hub::Inventory,
    };

    let hub_inv = Inventory {
        repo: "demo/repo".into(),
        revision: "0".repeat(40),
        gated: false,
        private: false,
        files: vec![candidate("config.json"), candidate("pytorch_model.bin")],
        tags: vec![],
        task: None,
        languages: vec![],
        license: None,
    };
    let hub_summary = hub_inv.summary();
    assert!(
        !hub_summary.to_ascii_lowercase().contains("pickle"),
        "unexpected pickle reason in Hub summary:\n{hub_summary}"
    );
    assert_mentions_supported_formats(&hub_summary);

    let gh_inv = ReleaseInventory {
        repo: "demo/repo".into(),
        tag: "v1.0.0".into(),
        html_url: "https://github.com/demo/repo/releases/tag/v1.0.0".into(),
        prerelease: false,
        assets: vec![
            ReleaseAsset {
                id: 1,
                name: "config.json".into(),
                size: 16,
                digest: None,
            },
            ReleaseAsset {
                id: 2,
                name: "pytorch_model.bin".into(),
                size: 64,
                digest: None,
            },
        ],
    };
    let gh_summary = gh_inv.summary();
    assert!(
        !gh_summary.to_ascii_lowercase().contains("pickle"),
        "unexpected pickle reason in GitHub summary:\n{gh_summary}"
    );
    assert_mentions_supported_formats(&gh_summary);
}
