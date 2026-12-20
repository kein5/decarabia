use decarabia::catalog::{ManifestPins, PinError};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");
const LOGMEL: &str = include_str!("fixtures/demo/catalog/logmel.toml");

fn declared(input: &str, format: &str) -> String {
    input.replace("format = \"onnx\"", &format!("format = '{format}'"))
}

fn rejects(input: &str, section: &'static str, field: &str) {
    assert_eq!(
        ManifestPins::default().pin(input.as_bytes()),
        Err(PinError::InvalidField {
            section,
            field: field.into()
        }),
        "{input}"
    );
}

#[test]
fn bin_requires_a_recognized_weight_format() {
    let bin = ASR.replace("asr/model.onnx", "asr/model.BiN");
    for format in ["onnx", " GGUF ", "　SafeTensors　"] {
        assert!(
            ManifestPins::default()
                .pin(declared(&bin, format).as_bytes())
                .is_ok()
        );
    }
    for format in [
        "custom",
        "pytorch",
        "onnxruntime",
        "gguf-q4",
        "json",
        "ctranslate2",
        ".onnx",
    ] {
        rejects(&declared(&bin, format), "artifacts", "path");
    }
    rejects(&bin.replace("format = \"onnx\"", ""), "variants", "format");
    for format in ["", " BiN ", ".bin", ".PTH"] {
        rejects(&declared(ASR, format), "variants", "format");
    }
}

#[test]
fn bin_policy_applies_to_each_source_and_companion() {
    let hub = ASR.replace("cpu/config.json", "cpu/config.BIN");
    let https = LOGMEL.replace("/frontend.onnx", "/model%2Eb%49n?download=1");
    for (input, field) in [(hub, "file"), (https, "url")] {
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
        rejects(&declared(&input, "custom"), "source", field);
    }
    let other = declared(LOGMEL, "custom")
        .replace("/frontend.onnx", "/model.bin.json?file=foo.bin#test.bin")
        .replace("LICENSE", "terms.bin");
    assert!(ManifestPins::default().pin(other.as_bytes()).is_ok());
}

#[test]
fn a_safe_declaration_only_applies_to_its_own_variant() {
    let (_, variant) = LOGMEL.split_once("[[variants]]").unwrap();
    let second = declared(variant, "other")
        .replace("onnx-cpu", "other")
        .replace("/frontend.onnx", "/frontend.bin");
    rejects(&format!("{LOGMEL}\n[[variants]]{second}"), "source", "url");
}

#[test]
fn data_formats_never_allow_pickle_names() {
    for format in ["onnx", "safetensors", "gguf"] {
        for extension in ["pt", "pth", "ckpt", "pkl", "pickle"] {
            let input =
                declared(ASR, format).replace("asr/model.onnx", &format!("model.{extension}"));
            rejects(&input, "artifacts", "path");
        }
    }
}
