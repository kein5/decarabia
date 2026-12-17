use decarabia::{catalog::snapshot_id, integrity::Sha256Digest};
use std::collections::BTreeMap;

#[test]
fn snapshot_matches_sorted_utf8_vector() {
    let entries = BTreeMap::from([
        (
            "設定.toml".parse().unwrap(),
            Sha256Digest::from_bytes(b"abc"),
        ),
        ("a.toml".parse().unwrap(), Sha256Digest::from_bytes(b"xyz")),
    ]);
    assert_eq!(
        snapshot_id(&entries).to_string(),
        "8efc950ef015870de84ea52c8391952c7cfd496ac1539c6d99e83f7214424390"
    );
}

#[test]
fn renaming_or_editing_a_file_changes_the_snapshot() {
    let id = |path: &str, bytes: &[u8]| {
        snapshot_id(&BTreeMap::from([(
            path.parse().unwrap(),
            Sha256Digest::from_bytes(bytes),
        )]))
    };
    let original = id("a.toml", b"abc");
    assert_ne!(original, id("b.toml", b"abc"));
    assert_ne!(original, id("a.toml", b"xyz"));
}
