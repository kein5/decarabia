//! Offline data for design §7. The .onnx files contain synthetic text only.
//! Never request the example URLs or pass these bytes to a runtime.

use decarabia::{
    catalog::ManifestPins,
    integrity::Sha256Digest,
    platform::{Runtime, Status, check_format, check_runtime},
    terms::{LicenseTerms, Redistribution, TextError},
};
use std::{fs, num::NonZeroU64, path::Path};
use toml::Table;

#[test]
fn demo_files_match_pins_and_detect_single_byte_changes() {
    let root = Path::new("tests/fixtures/demo");
    let asr = fs::read_to_string(root.join("catalog/ja-asr.toml")).unwrap();
    let logmel = fs::read_to_string(root.join("catalog/logmel.toml")).unwrap();
    let mut pins = ManifestPins::default();
    pins.pin(asr.as_bytes()).unwrap();
    pins.pin(logmel.as_bytes()).unwrap();
    for (id, version, text) in [
        ("demo/ja-asr", "1.2.0", &asr),
        ("demo/logmel", "1.0.3", &logmel),
    ] {
        assert_eq!(
            pins.get(&id.parse().unwrap(), &version.parse().unwrap()),
            Some(&Sha256Digest::from_bytes(text.as_bytes())),
            "{id} {version}"
        );
    }

    let asr = asr.parse::<Table>().unwrap();
    let logmel = logmel.parse::<Table>().unwrap();
    let frontend = &asr["variants"][0]["dependencies"][0];
    assert_eq!(frontend["role"].as_str(), Some("frontend"));
    assert_eq!(frontend["id"].as_str(), Some("demo/logmel"));
    assert_eq!(frontend["version"].as_str(), Some("^1.0"));
    assert_eq!(frontend["variant"].as_str(), Some("onnx-cpu"));
    assert_eq!(frontend["variant"], logmel["variants"][0]["id"]);

    let mut sizes = Vec::new();
    for (name, manifest) in [("ja-asr", asr), ("logmel", logmel)] {
        let variant = &manifest["variants"][0];
        for file in variant["artifacts"].as_array().unwrap() {
            let path = root
                .join("import")
                .join(name)
                .join(file["path"].as_str().unwrap());
            let mut bytes = fs::read(&path).unwrap();
            let pin = file["sha256"]
                .as_str()
                .unwrap()
                .parse::<Sha256Digest>()
                .unwrap();
            let size =
                NonZeroU64::try_from(u64::try_from(file["size"].as_integer().unwrap()).unwrap())
                    .unwrap();
            assert!(
                pin.verify_artifact(bytes.as_slice(), size).unwrap(),
                "{path:?}"
            );
            bytes[0] ^= 1;
            assert!(
                !pin.verify_artifact(bytes.as_slice(), size).unwrap(),
                "{path:?}"
            );
            sizes.push(size.get());
        }
    }
    assert_eq!(sizes, [22, 22, 27]);
}

#[test]
fn demo_verifies_both_license_texts_but_only_asr_requires_acceptance() {
    let root = Path::new("tests/fixtures/demo");
    for (name, requires_acceptance, redistribution) in [
        ("ja-asr", true, Redistribution::Denied),
        ("logmel", false, Redistribution::Unknown),
    ] {
        let manifest = fs::read_to_string(root.join(format!("catalog/{name}.toml")))
            .unwrap()
            .parse::<Table>()
            .unwrap();
        let license = &manifest["license"];
        let terms = LicenseTerms {
            expression: license["expression"].as_str().unwrap().into(),
            url: license["url"].as_str().unwrap().into(),
            text_sha256: license["text_sha256"].as_str().unwrap().parse().unwrap(),
            requires_acceptance: license["requires_acceptance"].as_bool().unwrap(),
            redistribution: Redistribution::parse(license["redistribution"].as_str().unwrap())
                .unwrap(),
        };
        assert_eq!(terms.requires_acceptance, requires_acceptance, "{name}");
        assert_eq!(terms.redistribution, redistribution, "{name}");
        let mut bytes = fs::read(root.join(format!("terms/{name}.txt"))).unwrap();
        assert_eq!(terms.verified_utf8_text(&bytes).unwrap().as_bytes(), bytes);
        bytes[0] ^= 1;
        assert_eq!(
            terms.verified_utf8_text(&bytes),
            Err(TextError::DigestMismatch),
            "{name}"
        );
    }
}

#[test]
fn demo_model_and_frontend_share_a_supported_runtime_and_format() {
    let supported = "1.18.0".parse().unwrap();
    let unsupported = "2.0.0".parse().unwrap();
    for name in ["ja-asr", "logmel"] {
        let manifest = fs::read_to_string(format!("tests/fixtures/demo/catalog/{name}.toml"))
            .unwrap()
            .parse::<Table>()
            .unwrap();
        let variant = &manifest["variants"][0];
        let requirements = &variant["requirements"];
        for (version, format, expected) in [
            (Some(&supported), "onnx", Status::Compatible),
            (Some(&unsupported), "onnx", Status::Incompatible),
            (None, "onnx", Status::Unknown),
            (None, "gguf", Status::Incompatible),
        ] {
            let runtime = Runtime {
                name: "onnxruntime",
                version,
            };
            let status = Status::overall([
                check_runtime(
                    requirements["runtime"].as_str().unwrap(),
                    requirements["runtime_version"].as_str().unwrap(),
                    Some(runtime),
                )
                .unwrap(),
                check_format(variant["format"].as_str().unwrap(), Some(&[format])),
            ]);
            assert_eq!(status, expected, "{name} {version:?} {format}");
        }
    }
}
