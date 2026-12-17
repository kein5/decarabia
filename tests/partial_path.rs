use decarabia::{integrity::Sha256Digest, store::partial_path};
use std::{io::ErrorKind, path::Path};

#[test]
fn partial_files_are_scoped_to_the_job_and_full_digest() {
    let root = Path::new("custom/store");
    for job in ["job-1", "job-2"] {
        for suffix in ["a", "b"] {
            let hex = format!("{}{suffix}", "1".repeat(63));
            let digest = hex.parse().unwrap();
            assert_eq!(
                partial_path(root, job, &digest).unwrap(),
                root.join("staging").join(job).join(format!("{hex}.part"))
            );
        }
    }
}

#[test]
fn job_names_must_be_single_portable_components() {
    let digest = Sha256Digest::from_bytes(b"model");
    for job in [
        "", ".", "..", "/job", "a/b", r"a\b", "C:job", "NUL", "job.", "job ",
    ] {
        assert_eq!(
            partial_path(Path::new("store"), job, &digest)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidInput,
            "{job:?}"
        );
    }
}
