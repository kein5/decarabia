use decarabia::{
    platform::{Field, Issue, Requirements, Status, check, check_runtime_version},
    resolve::InvalidComparison,
};

#[test]
fn each_field_accepts_alternatives_but_both_must_match() {
    let package = "demo/ja-asr".parse().unwrap();
    let plan = [Requirements {
        package: &package,
        os: &["linux", "windows"],
        arch: &["x86_64", "aarch64"],
    }];
    for os in ["linux", "windows"] {
        for arch in ["x86_64", "aarch64"] {
            let report = check(Some(os), Some(arch), plan);
            assert_eq!(report.status(), Status::Compatible);
            assert!(report.issues.is_empty());
        }
    }
    assert_eq!(
        check(Some("macos"), Some("x86_64"), plan).status(),
        Status::Incompatible
    );
    assert_eq!(
        check(Some("linux"), Some("x86"), plan).status(),
        Status::Incompatible
    );
}

#[test]
fn overall_compatibility_prioritizes_mismatches_regardless_of_order() {
    use Status::{Compatible, Incompatible, Unknown};

    assert_eq!(Status::overall([]), Compatible);
    assert_eq!(Status::overall([Compatible, Compatible]), Compatible);
    for (checks, expected) in [
        ([Unknown, Compatible, Compatible], Unknown),
        ([Unknown, Compatible, Incompatible], Incompatible),
    ] {
        assert_eq!(Status::overall(checks), expected);
        assert_eq!(Status::overall(checks.into_iter().rev()), expected);
    }
}

#[test]
fn dependency_mismatch_overrides_unknown_and_preserves_all_reasons() {
    let root = "demo/ja-asr".parse().unwrap();
    let dependency = "demo/logmel".parse().unwrap();
    let plan = [
        Requirements {
            package: &root,
            os: &["linux", "windows"],
            arch: &["x86_64"],
        },
        Requirements {
            package: &dependency,
            os: &["linux"],
            arch: &["x86_64"],
        },
    ];
    let report = check(Some("linux"), None, plan);
    assert_eq!(report.status(), Status::Unknown);
    assert_eq!(report.issues.len(), 2);

    let report = check(Some("windows"), None, plan);
    assert_eq!(report.status(), Status::Incompatible);
    assert_eq!(
        report.issues,
        [
            Issue {
                package: &root,
                field: Field::Arch,
                allowed: &["x86_64"],
                actual: None
            },
            Issue {
                package: &dependency,
                field: Field::Os,
                allowed: &["linux"],
                actual: Some("windows")
            },
            Issue {
                package: &dependency,
                field: Field::Arch,
                allowed: &["x86_64"],
                actual: None
            },
        ]
    );
}

#[test]
fn empty_alternatives_cannot_match_even_when_detection_fails() {
    let package = "demo/logmel".parse().unwrap();
    for (os, arch, field) in [
        (&[][..], &["x86_64"][..], Field::Os),
        (&["linux"][..], &[][..], Field::Arch),
    ] {
        let plan = [Requirements {
            package: &package,
            os,
            arch,
        }];
        let report = check(None, None, plan);
        assert_eq!(report.status(), Status::Incompatible);
        assert!(report.issues.contains(&Issue {
            package: &package,
            field,
            allowed: &[],
            actual: None,
        }));
        assert_eq!(
            check(Some("linux"), Some("x86_64"), plan).status(),
            Status::Incompatible
        );
    }
}

#[test]
fn runtime_version_must_meet_every_bound() {
    let required = ">=1.18.0, <2.0.0";
    for (version, expected) in [
        ("1.17.9", Status::Incompatible),
        ("1.18.0", Status::Compatible),
        ("1.20.1", Status::Compatible),
        ("2.0.0", Status::Incompatible),
    ] {
        let actual = version.parse().unwrap();
        assert_eq!(check_runtime_version(required, Some(&actual)), Ok(expected));
    }
}

#[test]
fn unknown_runtime_version_does_not_hide_invalid_requirements() {
    assert_eq!(check_runtime_version("^1.18", None), Ok(Status::Unknown));
    assert_eq!(
        check_runtime_version(">=1.18.0, <bad", None),
        Err(InvalidComparison(1))
    );
}

#[test]
fn runtime_identity_matters_even_when_the_version_is_unknown() {
    use Status::{Compatible, Incompatible, Unknown};
    use decarabia::platform::{Runtime, check_runtime};

    let supported = "1.18.0".parse().unwrap();
    let too_old = "1.17.0".parse().unwrap();
    let check = |actual| check_runtime("onnxruntime", ">=1.18.0", actual);
    assert_eq!(check(None), Ok(Unknown));
    for (name, version, expected) in [
        ("onnxruntime", Some(&supported), Compatible),
        ("onnxruntime", Some(&too_old), Incompatible),
        ("onnxruntime", None, Unknown),
        ("ONNXRuntime", Some(&supported), Incompatible),
        ("other", None, Incompatible),
    ] {
        assert_eq!(check(Some(Runtime { name, version })), Ok(expected));
    }
    let other = Runtime {
        name: "other",
        version: None,
    };
    for actual in [None, Some(other)] {
        assert_eq!(
            check_runtime("onnxruntime", "<bad", actual),
            Err(InvalidComparison(0))
        );
    }
}

#[test]
fn model_format_requires_an_exact_match_in_the_supported_list() {
    use decarabia::platform::check_format;

    assert_eq!(check_format("onnx", None), Status::Unknown);
    assert_eq!(check_format("onnx", Some(&[])), Status::Incompatible);
    let supported = Some(["gguf", "onnx"].as_slice());
    assert_eq!(check_format("onnx", supported), Status::Compatible);
    assert_eq!(check_format("ONNX", supported), Status::Incompatible);
    assert_eq!(check_format("onnx-ext", supported), Status::Incompatible);
}
