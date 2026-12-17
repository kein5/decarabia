use decarabia::integrity::{InvalidDigest, Sha256Digest};
use std::{
    io::{self, Read},
    num::NonZeroU64,
};

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn digest_requires_canonical_hex() {
    assert_eq!(ABC.parse::<Sha256Digest>().unwrap().to_string(), ABC);
    for bad in [
        ABC.to_uppercase(),
        ABC[1..].into(),
        format!("0{ABC}"),
        "g".repeat(64),
        "é".repeat(32),
        format!(" {}", &ABC[1..]),
    ] {
        assert_eq!(bad.parse::<Sha256Digest>(), Err(InvalidDigest));
    }
}

#[test]
fn verifies_raw_bytes_and_stops_at_first_excess_byte() {
    let digest = ABC.parse::<Sha256Digest>().unwrap();
    let size = NonZeroU64::new(3).unwrap();
    let chunks = &b"a"[..];
    assert!(
        digest
            .verify_artifact(chunks.chain(&b"bc"[..]), size)
            .unwrap()
    );
    for input in ["", "ab", "abd", "abc\n"] {
        assert!(!digest.verify_artifact(input.as_bytes(), size).unwrap());
    }
    assert!(
        !digest
            .verify_artifact(ABC.as_bytes(), NonZeroU64::MAX)
            .unwrap()
    );
    assert!(
        !digest
            .verify_artifact(&b"abc"[..], NonZeroU64::new(4).unwrap())
            .unwrap()
    );
    let mut long = io::repeat(0).take(100);
    assert!(!digest.verify_artifact(&mut long, size).unwrap());
    assert_eq!(long.limit(), 96);
}

#[test]
fn interrupted_reads_preserve_progress_and_do_not_hide_excess_bytes() {
    struct InterruptOnce(bool);
    impl Read for InterruptOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::take(&mut self.0) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(0)
        }
    }

    let digest = ABC.parse::<Sha256Digest>().unwrap();
    let size = NonZeroU64::new(3).unwrap();
    for (tail, expected, unread) in [("", true, ""), ("xy", false, "y")] {
        let mut extra = tail.as_bytes();
        let input = b"a"
            .as_slice()
            .chain(InterruptOnce(true))
            .chain(b"bc".as_slice())
            .chain(InterruptOnce(true))
            .chain(&mut extra);
        assert_eq!(digest.verify_artifact(input, size).unwrap(), expected);
        assert_eq!(extra, unread.as_bytes());
    }
}

#[test]
fn read_error_after_matching_prefix_is_not_eof() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    let input = (&b"abc"[..]).chain(Broken);
    let digest = ABC.parse::<Sha256Digest>().unwrap();
    assert_eq!(
        digest
            .verify_artifact(input, NonZeroU64::new(3).unwrap())
            .unwrap_err()
            .kind(),
        io::ErrorKind::BrokenPipe
    );
}

#[test]
fn license_digest_preserves_line_endings_whitespace_and_encoding() {
    let pin = "2da4c41ab9e5822edc730c75efd88a69bffce9994fd90cfd8252b96f29fb7d7c"
        .parse::<Sha256Digest>()
        .unwrap();
    assert_eq!(Sha256Digest::from_bytes(b"terms\n"), pin);
    for changed in ["terms", "terms\r\n", "terms \n", "\u{feff}terms\n"] {
        assert_ne!(Sha256Digest::from_bytes(changed.as_bytes()), pin);
    }
    assert_ne!(
        Sha256Digest::from_bytes("é".as_bytes()),
        Sha256Digest::from_bytes("e\u{301}".as_bytes())
    );
}
