use decarabia::catalog::{ManifestPins, PinError};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");

fn rejects(input: &str, field: &str) {
    let mut pins = ManifestPins::default();
    assert_eq!(
        pins.pin(input.as_bytes()),
        Err(PinError::InvalidField {
            section: "dependencies",
            field: field.into(),
        })
    );
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn dependency_ids_follow_the_same_rules_as_package_ids() {
    for id in ["logmel", "Demo/logmel", "demo/log/mel", "demo/"] {
        rejects(&ASR.replace("demo/logmel", id), "id");
    }
}

#[test]
fn roles_are_unique_per_parent_even_for_different_targets() {
    let (_, edge) = ASR.split_once("[[variants.dependencies]]").unwrap();
    let second = edge.replace("demo/logmel", "demo/other");
    for duplicate in [edge, &second] {
        rejects(
            &format!("{ASR}\n[[variants.dependencies]]{duplicate}"),
            "role",
        );
    }

    let other_role = edge.replace("frontend", "alternate");
    let valid = format!("{ASR}\n[[variants.dependencies]]{other_role}");
    assert!(ManifestPins::default().pin(valid.as_bytes()).is_ok());

    let (_, variant) = ASR.split_once("[[variants]]").unwrap();
    let other = variant.replacen("onnx-cpu", "onnx-gpu", 1);
    let valid = format!("{ASR}\n[[variants]]{other}");
    assert!(ManifestPins::default().pin(valid.as_bytes()).is_ok());
}

#[test]
fn dependency_versions_must_be_nonblank_like_project_requirements() {
    for blank in ["", "  ", "\u{3000}"] {
        rejects(&ASR.replace("^1.0", blank), "version");
    }
}
