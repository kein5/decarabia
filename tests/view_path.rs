use decarabia::store::view_path;
use std::{io::ErrorKind, path::Path};

#[test]
fn each_generation_preserves_the_package_and_artifact_layout() {
    let root = Path::new("custom/store");
    let package = "demo/ja-asr".parse().unwrap();
    let config = "asr/config.json".parse().unwrap();
    for generation in ["gen-1", "gen-2"] {
        assert_eq!(
            view_path(root, generation, &package, &config).unwrap(),
            root.join("views")
                .join(generation)
                .join("demo/ja-asr/asr/config.json")
        );
    }
}

#[test]
fn generation_and_package_components_must_be_portable() {
    let file = "model.onnx".parse().unwrap();
    for (generation, id) in [
        ("", "demo/asr"),
        ("..", "demo/asr"),
        ("one/two", "demo/asr"),
        (r"one\two", "demo/asr"),
        ("NUL", "demo/asr"),
        ("gen", "con/asr"),
        ("gen", "demo/aux"),
    ] {
        let package = id.parse().unwrap();
        assert_eq!(
            view_path(Path::new("store"), generation, &package, &file)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidInput,
            "{generation:?} {id}"
        );
    }
}
