use decarabia::{
    integrity::Sha256Digest,
    store::{blob_path, manifest_path, terms_path},
};
use std::path::Path;

#[test]
fn database_lives_directly_under_the_selected_store_root() {
    let root = Path::new("custom/store");
    assert_eq!(
        decarabia::store::database_path(root),
        Path::new("custom/store/db.sqlite3")
    );
}

#[test]
fn content_paths_keep_full_digest_and_separate_terms_from_blobs() {
    let root = Path::new("custom/store");
    let hex = format!("0a{}", "b".repeat(62));
    let digest = hex.parse::<Sha256Digest>().unwrap();
    assert_eq!(
        blob_path(root, &digest),
        root.join("blobs/sha256/0a").join(&hex)
    );
    assert_eq!(
        terms_path(root, &digest),
        root.join("terms/sha256").join(&hex)
    );
    let other = format!("0a{}", "c".repeat(62)).parse().unwrap();
    assert_ne!(blob_path(root, &digest), blob_path(root, &other));
}

#[test]
fn manifest_paths_preserve_catalog_layout_within_each_snapshot() {
    let root = Path::new("custom/store");
    let path = "音声/ja-asr.toml".parse().unwrap();
    for suffix in ["a", "b"] {
        let hex = format!("{}{suffix}", "1".repeat(63));
        let snapshot = hex.parse().unwrap();
        assert_eq!(
            manifest_path(root, &snapshot, &path),
            root.join("catalog")
                .join(hex)
                .join("音声")
                .join("ja-asr.toml")
        );
    }
}
