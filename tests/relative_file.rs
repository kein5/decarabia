use decarabia::manifest::{InvalidRelativeFile, RelativeFile};

#[test]
fn preserves_relative_spelling() {
    for path in [
        "asr/model.onnx",
        "cpu/config.json",
        "frontend.onnx",
        "音声/辞書 1.txt",
        "音声/辞書\u{3000}1.txt",
        ".config",
        "A..B",
        "com10/lpt1x",
        "auxiliary/file",
        "e\u{301}.json",
    ] {
        assert_eq!(path.parse::<RelativeFile>().unwrap().to_string(), path);
    }
}

#[test]
fn rejects_ambiguous_or_absolute_names_before_normalization() {
    for path in [
        "",
        "/",
        "/a",
        "a/",
        "a//b",
        ".",
        "..",
        "./a",
        "a/./b",
        "a/../b",
        "../a",
        r"a\b",
        r"\\server\share",
        "C:/a",
        "C:a",
        "a:stream",
        "a./b",
        "a /b",
        "a.",
        "a ",
        "dir\u{3000}/model",
        "model\u{a0}",
        "a\0b",
        "a\nb",
        "a<b",
        "a>b",
        "a\"b",
        "a|b",
        "a?b",
        "a*b",
    ] {
        assert_eq!(
            path.parse::<RelativeFile>(),
            Err(InvalidRelativeFile),
            "{path:?}"
        );
    }
}

#[test]
fn rejects_devices_in_any_component_even_with_extensions() {
    for name in [
        "con",
        "prN",
        "AUX.txt",
        "nul.tar.gz",
        "NUL .bin",
        "CONIN$",
        "conout$.log",
        "COM1",
        "com9.txt",
        "lpt1",
        "LPT9",
        "com¹",
        "LPT²",
        "Com³.dat",
    ] {
        for path in [
            name.to_string(),
            format!("dir/{name}/x"),
            format!("dir/{name}"),
        ] {
            assert_eq!(
                path.parse::<RelativeFile>(),
                Err(InvalidRelativeFile),
                "{path:?}"
            );
        }
    }
}
