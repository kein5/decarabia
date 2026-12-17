use decarabia::{
    integrity::Sha256Digest,
    resume::{ContentRange, Recovery, ResponseAction, prepare_partial},
};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    num::NonZeroU64,
    path::PathBuf,
};

struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn partial(name: &str) -> (Partial, File) {
    let path = std::env::temp_dir().join(format!("decarabia-{name}-{}.part", std::process::id()));
    let mut file = File::create_new(&path).unwrap();
    let guard = Partial(path);
    file.write_all(b"abcde").unwrap();
    (guard, file)
}

const TAG: &[u8] = b"\"v1\"";

#[test]
fn resume_replaces_only_the_uncommitted_tail() {
    let (path, mut file) = partial("resume");
    let size = NonZeroU64::new(6).unwrap();
    assert_eq!(
        prepare_partial(&mut file, size, 3, Some(TAG)).unwrap(),
        Recovery::Resume {
            offset: NonZeroU64::new(3).unwrap(),
            if_range: TAG
        }
    );
    assert_eq!(fs::read(&path.0).unwrap(), b"abc");
    file.write_all(b"XYZ").unwrap();
    assert_eq!(fs::read(&path.0).unwrap(), b"abcXYZ");
}

#[test]
fn reopened_checkpoint_appends_the_range_without_overwriting_the_prefix() {
    let (path, file) = partial("reopen");
    file.sync_all().unwrap();
    drop(file);
    let mut file = File::options()
        .read(true)
        .write(true)
        .open(&path.0)
        .unwrap();
    let size = NonZeroU64::new(8).unwrap();
    let request = prepare_partial(&mut file, size, 5, Some(TAG)).unwrap();
    let range = ContentRange::parse("bytes 5-7/8");
    assert_eq!(
        request.response_action(size, 206, Some(TAG), range, 3),
        ResponseAction::Append
    );
    file.write_all(b"fgh").unwrap();
    file.sync_all().unwrap();
    assert_eq!(
        prepare_partial(&mut file, size, 8, None).unwrap(),
        Recovery::Verify
    );
    let pin = Sha256Digest::from_bytes(b"abcdefgh");
    assert!(pin.verify_artifact(file, size).unwrap());
}

#[test]
fn complete_checkpoint_rewinds_for_local_verification() {
    let (_path, mut file) = partial("verify");
    let size = NonZeroU64::new(4).unwrap();
    assert_eq!(
        prepare_partial(&mut file, size, 4, None).unwrap(),
        Recovery::Verify
    );
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"abcd");
}

#[test]
fn restart_clears_short_or_unvalidated_data_without_extending_it() {
    let size = NonZeroU64::new(8).unwrap();
    for (committed, tag) in [(6, Some(TAG)), (3, None)] {
        let (_path, mut file) = partial("restart");
        assert_eq!(
            prepare_partial(&mut file, size, committed, tag).unwrap(),
            Recovery::Restart
        );
        assert_eq!(file.metadata().unwrap().len(), 0);
        assert_eq!(file.stream_position().unwrap(), 0);
    }
}

#[test]
fn failed_truncation_does_not_authorize_an_append() {
    let (path, file) = partial("readonly");
    drop(file);
    let mut reader = File::open(&path.0).unwrap();
    let size = NonZeroU64::new(6).unwrap();
    assert!(prepare_partial(&mut reader, size, 3, Some(TAG)).is_err());
    assert_eq!(fs::read(&path.0).unwrap(), b"abcde");
}
