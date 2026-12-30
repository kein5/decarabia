use decarabia::{catalog::ManifestPins, draft, integrity::Sha256Digest};
use std::{fs, path::Path};
use toml::Table;

#[test]
fn pin_measured_hub_examples_together() {
    let mut pins = ManifestPins::default();
    for (name, repo, revision, file, size, sha256) in [
        (
            "embeddinggemma-300m",
            "google/embeddinggemma-300m",
            "57c266a740f537b4dc058e1b0cda161fd15afa75",
            "2_Dense/model.safetensors",
            9_437_272,
            "c327f2acb00149676ade24a75e11eb6ebbd367f9ee050267ba56829d2979f702",
        ),
        (
            "flux-1-dev",
            "black-forest-labs/FLUX.1-dev",
            "45d95c497444bbaebe766e1528792fc9158c0c3a",
            "vae/diffusion_pytorch_model.safetensors",
            167_666_902,
            "f5b59a26851551b67ae1fe58d32e76486e1e812def4696a4bea97f16604d40a3",
        ),
        (
            "silero-vad",
            "onnx-community/silero-vad",
            "e71cae966052b992a7eca6b17738916ce0eca4ec",
            "onnx/model_int8.onnx",
            639_383,
            "90b026c95f054d59d7bf79387b0ed93c8950f35a4d8b741cd78d4bb23a7d2776",
        ),
    ] {
        let path = Path::new("examples/manifests").join(format!("{name}.toml"));
        let input = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        pins.pin(input.as_bytes())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let manifest = input.parse::<Table>().unwrap();
        assert_eq!(
            manifest["package"]["id"].as_str().unwrap(),
            format!("example/{name}")
        );
        let [variant] = manifest["variants"].as_array().unwrap().as_slice() else {
            panic!("expected one selected variant for {name}");
        };
        let [artifact] = variant["artifacts"].as_array().unwrap().as_slice() else {
            panic!("expected one measured file for {name}");
        };
        let source = &artifact["source"];
        assert_eq!(source["kind"].as_str(), Some("huggingface"));
        assert_eq!(source["repo"].as_str(), Some(repo));
        assert_eq!(source["revision"].as_str(), Some(revision));
        assert_eq!(source["file"].as_str(), Some(file));
        assert_eq!(artifact["path"], source["file"]);
        assert_eq!(artifact["size"].as_integer(), Some(size));
        assert_eq!(artifact["sha256"].as_str(), Some(sha256));
        assert_eq!(artifact["sha256_origin"].as_str(), Some("hub-api"));

        let license = &manifest["license"];
        assert_eq!(license["requires_acceptance"].as_bool(), Some(true));
        assert_eq!(license["redistribution"].as_str(), Some("unknown"));
        if name == "silero-vad" {
            assert_eq!(license["expression"].as_str(), Some("MIT"));
            assert_eq!(
                license["text_sha256"].as_str(),
                Some("2e63e9a38b6e8fc0c7bc37ce174caca1862870856c6daf5697cfb785e925520b")
            );
        } else {
            assert_eq!(license["expression"].as_str(), Some(draft::UNKNOWN));
            let notice = Sha256Digest::from_bytes(draft::DISCLOSURE.as_bytes());
            assert_eq!(
                license["text_sha256"].as_str(),
                Some(notice.to_string().as_str())
            );
        }
    }
}
