use decarabia::integrity::{CopyStatus::*, LocalCopies, Sha256Digest};
use std::{
    io::{self, ErrorKind, Read},
    num::NonZeroU64,
};

const ORIGINAL: &[u8] = include_bytes!("fixtures/demo/import/logmel/frontend.onnx");

#[test]
fn one_byte_damage_is_attributed_to_the_correct_copy() {
    let pin = Sha256Digest::from_bytes(ORIGINAL);
    let size = NonZeroU64::new(ORIGINAL.len() as u64).unwrap();
    let mut damaged = ORIGINAL.to_vec();
    damaged[0] ^= 1;
    let copies = [(ORIGINAL, Verified), (damaged.as_slice(), Mismatch)];
    for (blob, expected_blob) in copies {
        for (view, expected_view) in copies {
            assert_eq!(
                pin.verify_local_copies(size, Ok(blob), Ok(view)),
                LocalCopies {
                    blob: expected_blob,
                    view: expected_view
                }
            );
        }
    }
}

#[test]
fn missing_and_unreadable_files_do_not_hide_the_other_result() {
    let pin = Sha256Digest::from_bytes(ORIGINAL);
    let size = NonZeroU64::new(ORIGINAL.len() as u64).unwrap();
    let missing = Err::<&[u8], _>(ErrorKind::NotFound.into());
    assert_eq!(
        pin.verify_local_copies(size, missing, Ok(ORIGINAL)),
        LocalCopies {
            blob: Missing,
            view: Verified
        }
    );
    let denied = Err::<&[u8], _>(ErrorKind::PermissionDenied.into());
    assert_eq!(
        pin.verify_local_copies(size, Ok(&ORIGINAL[1..]), denied),
        LocalCopies {
            blob: Mismatch,
            view: Unreadable(ErrorKind::PermissionDenied)
        }
    );

    struct FailedRead;
    impl Read for FailedRead {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(ErrorKind::NotFound.into())
        }
    }
    assert_eq!(
        pin.verify_local_copies(size, Ok(FailedRead), Ok(ORIGINAL)),
        LocalCopies {
            blob: Unreadable(ErrorKind::NotFound),
            view: Verified
        }
    );
}
