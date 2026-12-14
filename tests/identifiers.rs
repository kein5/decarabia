use decarabia::manifest::{InvalidId, PackageId, VariantId};

#[test]
fn design_examples_and_boundary_cases_round_trip() {
    for id in ["demo/ja-asr", "demo/logmel", "0/a", "a--b/9-"] {
        assert_eq!(id.parse::<PackageId>().unwrap().to_string(), id);
    }
    for id in ["onnx-cpu", "0", "a--b", "9-"] {
        assert_eq!(id.parse::<VariantId>().unwrap().to_string(), id);
    }
}

#[test]
fn package_requires_exactly_two_components() {
    for id in ["", "demo", "/", "a/b/c", "a//b", "a/b/", "/a/b", r"a\b"] {
        assert_eq!(id.parse::<PackageId>(), Err(InvalidId::Package), "{id:?}");
    }
}

#[test]
fn every_component_is_checked_without_normalization() {
    for part in [
        "", "-", "-a", "A", "aB", "a_b", ".", "..", "a.b", " a", "a ", "a\n", "a\0", "é", "a９",
    ] {
        assert_eq!(
            part.parse::<VariantId>(),
            Err(InvalidId::Variant),
            "{part:?}"
        );
        for id in [format!("{part}/b"), format!("a/{part}")] {
            assert_eq!(id.parse::<PackageId>(), Err(InvalidId::Package), "{id:?}");
        }
    }
    assert_eq!("a/b".parse::<VariantId>(), Err(InvalidId::Variant));
}
