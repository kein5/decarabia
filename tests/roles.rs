use decarabia::manifest::{ArtifactRoles, RelativeFile, RoleError};

#[test]
fn split_weights_are_ordered_and_never_silently_reduced_to_one_path() {
    let first = "asr/model-01".parse::<RelativeFile>().unwrap();
    let second = "asr/model-02".parse().unwrap();
    let config = "asr/config.json".parse().unwrap();
    let roles = ArtifactRoles::new([
        ("weights", &second),
        ("config", &config),
        ("weights", &first),
    ])
    .unwrap();
    assert_eq!(roles.paths("weights"), [&first, &second]);
    assert_eq!(roles.single("weights"), Err(RoleError::MultiplePaths));
    assert_eq!(roles.single("config"), Ok(&config));
    assert!(roles.paths("dictionary").is_empty());
    assert_eq!(roles.single("dictionary"), Err(RoleError::MissingRole));
}

#[test]
fn weights_are_required_and_destinations_are_unique_across_roles() {
    let file = "model".parse().unwrap();
    assert_eq!(
        ArtifactRoles::new([]).unwrap_err(),
        RoleError::MissingWeights
    );
    assert_eq!(
        ArtifactRoles::new([("config", &file)]).unwrap_err(),
        RoleError::MissingWeights
    );
    for role in ["weights", "config"] {
        assert_eq!(
            ArtifactRoles::new([("weights", &file), (role, &file.clone())]).unwrap_err(),
            RoleError::DuplicatePath
        );
    }
}

#[test]
fn rejects_aliases_and_file_directory_conflicts_in_either_order() {
    for (left, right) in [
        ("asr", "asr/model.onnx"),
        ("asr/data", "ASR/data/part/01"),
        ("asr/Model.ONNX", "ASR/model.onnx"),
        ("café", "cafe\u{301}"),
        ("Straße", "STRASSE"),
        ("É", "e\u{301}/part"),
        ("ガ/model", "カ\u{3099}/model"),
    ] {
        let a = left.parse().unwrap();
        let b = right.parse().unwrap();
        for (first, second) in [(&a, &b), (&b, &a)] {
            assert_eq!(
                ArtifactRoles::new([("weights", first), ("config", second)]).unwrap_err(),
                RoleError::DuplicatePath,
                "{left} and {right}"
            );
        }
    }
}

#[test]
fn shared_directories_and_prefixes_preserve_original_names() {
    let paths = ["asr-1", "asr/É", "asr/Éclair"].map(|s| s.parse::<RelativeFile>().unwrap());
    let roles = ArtifactRoles::new(paths.iter().map(|p| ("weights", p))).unwrap();
    assert_eq!(roles.paths("weights"), paths.each_ref());
}

#[test]
fn blank_roles_are_invalid_even_when_weights_are_present() {
    let weights = "model.onnx".parse().unwrap();
    let config = "config.json".parse().unwrap();
    for blank in ["", "  ", "\u{3000}"] {
        let result = ArtifactRoles::new([("weights", &weights), (blank, &config)]);
        assert_eq!(result.unwrap_err(), RoleError::BlankRole, "{blank:?}");
    }
}
