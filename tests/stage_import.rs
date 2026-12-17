use decarabia::{integrity::Sha256Digest, store::stage_import};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    num::NonZeroU64,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = "tests/fixtures/demo/import/logmel/frontend.onnx";
const EXPECTED: &[u8] = include_bytes!("fixtures/demo/import/logmel/frontend.onnx");

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn staging() -> (Scratch, File) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "decarabia-{}-{}.part",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    (Scratch(path), file)
}

#[test]
fn stages_and_rereads_a_local_file_without_changing_the_original() {
    let (temp, mut file) = staging();
    let size = NonZeroU64::new(EXPECTED.len() as u64).unwrap();
    let digest = Sha256Digest::from_bytes(EXPECTED);
    assert!(stage_import(File::open(SOURCE).unwrap(), &mut file, size, &digest).unwrap());
    assert_eq!(fs::read(&temp.0).unwrap(), EXPECTED);
    assert_eq!(fs::read(SOURCE).unwrap(), EXPECTED);
}

#[test]
fn rejects_short_changed_and_oversized_sources_with_bounded_writes() {
    let size = NonZeroU64::new(3).unwrap();
    let digest = Sha256Digest::from_bytes(b"abc");
    for input in ["ab", "abd", "abcdef"] {
        let (temp, mut file) = staging();
        let mut source = input.as_bytes();
        assert!(!stage_import(&mut source, &mut file, size, &digest).unwrap());
        assert_eq!(
            fs::read(&temp.0).unwrap(),
            &input.as_bytes()[..input.len().min(3)]
        );
        assert_eq!(source.len(), input.len().saturating_sub(4));
    }
}

#[test]
fn never_overwrites_existing_data_or_treats_a_read_error_as_eof() {
    let (temp, mut file) = staging();
    let digest = Sha256Digest::from_bytes(b"a");
    let size = NonZeroU64::MIN;
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    let source = (&b"a"[..]).chain(Broken);
    assert_eq!(
        stage_import(source, &mut file, size, &digest)
            .unwrap_err()
            .kind(),
        io::ErrorKind::BrokenPipe
    );
    file.write_all(b"bc").unwrap();
    assert_eq!(
        stage_import(&b"d"[..], &mut file, size, &digest)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(fs::read(&temp.0).unwrap(), b"abc");
}

#[test]
fn rejects_a_staged_byte_changed_at_source_eof() {
    struct CorruptAtEof(File);
    impl Read for CorruptAtEof {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.write_all(b"x")?;
            Ok(0)
        }
    }

    let (temp, mut file) = staging();
    let writer = OpenOptions::new().write(true).open(&temp.0).unwrap();
    let source = b"abc".as_slice().chain(CorruptAtEof(writer));
    let digest = Sha256Digest::from_bytes(b"abc");
    let size = NonZeroU64::new(3).unwrap();
    let accepted = stage_import(source, &mut file, size, &digest).unwrap();
    assert_eq!(fs::read(&temp.0).unwrap(), b"xbc");
    assert!(!accepted);
}

#[test]
fn requires_readback_even_when_source_matches() {
    let (temp, file) = staging();
    drop(file);
    let mut write_only = OpenOptions::new().write(true).open(&temp.0).unwrap();
    let digest = Sha256Digest::from_bytes(b"a");
    assert!(stage_import(&b"a"[..], &mut write_only, NonZeroU64::MIN, &digest).is_err());
    assert_eq!(fs::read(&temp.0).unwrap(), b"a");
}
