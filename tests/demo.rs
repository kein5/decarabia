//! Offline data for design §7. The .onnx files contain synthetic text only.
//! Never request the example URLs or pass these bytes to a runtime.

use decarabia::integrity::Sha256Digest;
use sha2::{Digest, Sha256};
use std::{fs, num::NonZeroU64, path::Path};
use toml::Table;

#[test]
fn demo_files_match_pins_and_detect_single_byte_changes() {
    let root = Path::new("tests/fixtures/demo");
    let mut sizes = Vec::new();
    for name in ["ja-asr", "logmel"] {
        let text = fs::read_to_string(root.join(format!("catalog/{name}.toml"))).unwrap();
        let manifest = text.parse::<Table>().unwrap();
        let terms = fs::read(root.join(format!("terms/{name}.txt"))).unwrap();
        assert_eq!(
            manifest["license"]["text_sha256"].as_str().unwrap(),
            format!("{:x}", Sha256::digest(terms))
        );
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
