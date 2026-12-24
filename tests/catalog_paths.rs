use decarabia::catalog::{ManifestPins, PinError};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");

fn rejects(input: &str, section: &'static str, field: &str) {
    let mut pins = ManifestPins::default();
    assert_eq!(
        pins.pin(input.as_bytes()),
        Err(PinError::InvalidField {
            section,
            field: field.into()
        })
    );
    assert!(pins.pin(ASR.as_bytes()).is_ok());
}

#[test]
fn checks_destination_and_hub_file_names_before_pinning() {
    for bad in [
        "../model",
        "/model",
        "dir//model",
        "aux.onnx",
        "dir\u{3000}/model",
        "model\u{a0}",
    ] {
        rejects(&ASR.replace("asr/config.json", bad), "artifacts", "path");
        rejects(&ASR.replace("cpu/config.json", bad), "source", "file");
    }
}

#[test]
fn rejects_collisions_across_roles_including_normalized_parent_paths() {
    let input = ASR.replace("asr/model.onnx", "asr/café");
    for alias in ["asr/café", "ASR/CAFÉ", "asr/cafe\u{301}/config.json", "asr"] {
        rejects(
            &input.replace("asr/config.json", alias),
            "artifacts",
            "path",
        );
    }
}

#[test]
fn each_variant_needs_weights_and_can_have_multiple_shards() {
    let without = ASR.replace("role = \"weights\"", "role = \"config\"");
    rejects(&without, "artifacts", "role");
    let shards = ASR.replace("role = \"config\"", "role = \"weights\"");
    assert!(ManifestPins::default().pin(shards.as_bytes()).is_ok());
}

#[test]
fn rejects_pickle_destinations_before_pinning() {
    for name in [
        "asr/model.pkl",
        "model.PiCkLe",
        ".PKL",
        "model.pth",
        "model.PT",
        "model.CkPt",
    ] {
        rejects(&ASR.replace("asr/model.onnx", name), "artifacts", "path");
    }
}

#[test]
fn rejects_pickle_hub_files_even_with_an_onnx_destination() {
    for name in [
        "cpu/model.pickle",
        "model.PkL",
        "model.PtH",
        "model.pt",
        "model.ckpt",
    ] {
        rejects(&ASR.replace("cpu/model.onnx", name), "source", "file");
    }
}

#[test]
fn pickle_extensions_before_another_format_do_not_block_a_name() {
    let input = ASR.replace("asr/model.onnx", "archive.pkl/model.pickle.json");
    assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
}

#[test]
fn rejects_pickle_https_sources_even_with_an_onnx_destination() {
    let manifest = include_str!("fixtures/demo/catalog/logmel.toml");
    let license = ASR.replace("terms-v2.txt", "terms.pt");
    assert!(ManifestPins::default().pin(license.as_bytes()).is_ok());
    for name in [
        "model.pth",
        "model.PKL",
        "model.pt?download=1",
        "model.ckpt#v1",
        "model%2Ep%74h",
    ] {
        rejects(
            &manifest.replace("/frontend.onnx", &format!("/{name}")),
            "source",
            "url",
        );
    }
    for name in ["model.bin", "model.pth.json", "model.onnx?name=model.pt"] {
        let input = manifest.replace("/frontend.onnx", &format!("/{name}"));
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    }
}

#[test]
fn a_pickle_source_rejects_the_entire_batch() {
    let mut pins = ManifestPins::default();
    let release = ASR.replace("1.2.0", "1.2.1");
    for next in [
        release.replace("cpu/model.onnx", "cpu/model.pth"),
        release
            .replace("format = \"onnx\"", "format = 'other'")
            .replace("cpu/model.onnx", "cpu/model.bin"),
    ] {
        assert_eq!(
            pins.pin_batch([ASR.as_bytes(), next.as_bytes()]),
            Err(PinError::InvalidField {
                section: "source",
                field: "file".into(),
            })
        );
        assert!(
            pins.pinned_releases(&"demo/ja-asr".parse().unwrap())
                .next()
                .is_none()
        );
    }
}
