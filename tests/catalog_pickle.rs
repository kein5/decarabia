use decarabia::catalog::{ManifestPins, PinError};

const ASR: &str = include_str!("fixtures/demo/catalog/ja-asr.toml");
const LOGMEL: &str = include_str!("fixtures/demo/catalog/logmel.toml");
const GITHUB: &str = r#"
[variants.artifacts.source]
kind = "github-release"
repo = "demo/asr"
tag = "v1"
asset = "model.onnx"
"#;

const WRAPPED: [&str; 16] = [
    "checkpoint.pth.tar",
    "model.PT.Tar",
    "model.pt.zip",
    "model.pth.tar.gz",
    "model.ckpt.tar.bz2",
    "frame.pkl.gz",
    "frame.pkl.bz2",
    "frame.pickle.xz",
    "frame.pkl.zst",
    "frame.pkl.z",
    "frame.pkl.lzma",
    "frame.pkl.lz4",
    "model.pth.tgz",
    "model.pt.tbz2",
    "model.ckpt.TXZ",
    "model.pth.tzst",
];

fn github() -> String {
    let (head, _) = LOGMEL.split_once("[variants.artifacts.source]").unwrap();
    format!("{head}{GITHUB}")
}

fn url(name: &str) -> String {
    LOGMEL.replace("/frontend.onnx", &format!("/{name}"))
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
fn compression_does_not_hide_a_pickle_name() {
    let github = github();
    assert!(ManifestPins::default().pin(github.as_bytes()).is_ok());
    for format in ["onnx", "safetensors", "gguf", "custom"] {
        let declared =
            |input: &str| input.replace("format = \"onnx\"", &format!("format = \"{format}\""));
        for name in WRAPPED {
            for (input, section, field) in [
                (ASR.replace("asr/model.onnx", name), "artifacts", "path"),
                (ASR.replace("cpu/model.onnx", name), "source", "file"),
                (url(name), "source", "url"),
                (
                    github.replace("asset = \"model.onnx\"", &format!("asset = \"{name}\"")),
                    "source",
                    "asset",
                ),
            ] {
                rejects(&declared(&input), section, field);
            }
        }
    }
}

#[test]
fn compression_does_not_hide_an_escaped_pickle_url() {
    for name in ["model%2Epth%2Etar", "model.p%6Bl.gz?download=1#v1"] {
        rejects(&url(name), "source", "url");
    }
}

#[test]
fn compression_does_not_hide_a_pickle_format() {
    for format in ["pth.tar", " .PKL.gz ", "pickle.tar.xz"] {
        let input = ASR.replace("format = \"onnx\"", &format!("format = \"{format}\""));
        rejects(&input, "variants", "format");
    }
}

#[test]
fn compressed_names_without_a_pickle_extension_still_pin() {
    for name in [
        "voices.tar.gz",
        "voices.tgz",
        "vocab.json.gz",
        "corpus.en-pt.gz",
        "runs.pkl/vocab.gz",
        "model.pth.json",
        "tar.gz",
    ] {
        for input in [
            ASR.replace("asr/config.json", name),
            ASR.replace("cpu/config.json", name),
            url(name),
        ] {
            assert!(
                ManifestPins::default().pin(input.as_bytes()).is_ok(),
                "{input}"
            );
        }
    }
}

#[test]
fn compressed_bin_names_follow_the_bin_rule() {
    let github = github();
    for name in [
        "model.bin.gz",
        "model.BIN.zip",
        "model.bin.tar.gz",
        "model.bin.tgz",
    ] {
        for (input, section, field) in [
            (ASR.replace("asr/model.onnx", name), "artifacts", "path"),
            (ASR.replace("cpu/model.onnx", name), "source", "file"),
            (url(name), "source", "url"),
            (
                github.replace("asset = \"model.onnx\"", &format!("asset = \"{name}\"")),
                "source",
                "asset",
            ),
        ] {
            let declared = |format: &str| {
                input.replace("format = \"onnx\"", &format!("format = \"{format}\""))
            };
            for format in ["onnx", "safetensors", "gguf"] {
                assert!(
                    ManifestPins::default()
                        .pin(declared(format).as_bytes())
                        .is_ok(),
                    "{name} {format}"
                );
            }
            for format in ["custom", "pytorch", "fasttext"] {
                rejects(&declared(format), section, field);
            }
        }
    }
    for format in ["bin.gz", ".BIN.zip"] {
        let input = ASR.replace("format = \"onnx\"", &format!("format = \"{format}\""));
        rejects(&input, "variants", "format");
    }
}
