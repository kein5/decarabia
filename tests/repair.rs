use decarabia::{
    integrity::{CopyStatus::*, Sha256Digest},
    repair::{BlobAction::*, ReadError, plan},
};
use std::{error::Error, io::ErrorKind, num::NonZeroU64};

#[test]
fn one_byte_damage_uses_the_other_verified_copy() {
    let pin = Sha256Digest::from_bytes(b"abc");
    let size = NonZeroU64::new(3).unwrap();
    let good = &b"abc"[..];
    let bad = &b"abd"[..];
    let copies = pin.verify_local_copies(size, Ok(good), Ok(bad));
    let repair = plan(&pin, copies.blob, &[copies.view], false).unwrap();
    assert_eq!(repair.blob, Keep);
    assert!(!repair.quarantine_blob);
    assert_eq!(repair.rebuild_views, [0]);

    let copies = pin.verify_local_copies(size, Ok(bad), Ok(good));
    for offline in [true, false] {
        let repair = plan(
            &pin,
            copies.blob,
            &[Mismatch, copies.view, Missing, Verified],
            offline,
        )
        .unwrap();
        assert_eq!(repair.blob, CopyView(1));
        assert!(repair.quarantine_blob);
        assert_eq!(repair.rebuild_views, [0, 2]);
    }
}

#[test]
fn offline_repair_prefers_the_verified_blob_and_restores_a_missing_one() {
    let pin = Sha256Digest::from_bytes(b"abc");
    let views = [Mismatch, Verified, Missing];
    for (blob, action) in [(Verified, Keep), (Missing, CopyView(1))] {
        let repair = plan(&pin, blob, &views, true).unwrap();
        assert_eq!(repair.blob, action);
        assert!(!repair.quarantine_blob);
        assert_eq!(repair.rebuild_views, [0, 2]);
    }
}

#[test]
fn no_local_source_reports_the_digest_offline_and_only_quarantines_corruption() {
    let pin = Sha256Digest::from_bytes(b"abc");
    for blob in [Missing, Mismatch] {
        let repair = plan(&pin, blob, &[Missing, Mismatch], true).unwrap();
        assert_eq!(repair.blob, MissingOffline(&pin));
        assert_eq!(repair.quarantine_blob, blob == Mismatch);
        assert_eq!(plan(&pin, blob, &[], false).unwrap().blob, FetchPinned);
    }
}

#[test]
fn read_failures_cannot_authorize_replacement() {
    let pin = Sha256Digest::from_bytes(b"abc");
    let denied = ErrorKind::PermissionDenied;
    assert_eq!(
        plan(&pin, Unreadable(denied), &[Verified], false),
        Err(ReadError::Blob(denied))
    );
    assert_eq!(
        plan(&pin, Mismatch, &[Verified, Unreadable(denied)], false),
        Err(ReadError::View(1, denied))
    );
}

#[test]
fn repair_errors_identify_the_unreadable_copy_and_cause() {
    let denied = ErrorKind::PermissionDenied;
    let interrupted = ErrorKind::Interrupted;
    let blob: Box<dyn Error> = ReadError::Blob(denied).into();
    let view: Box<dyn Error> = ReadError::View(1, interrupted).into();

    assert_eq!(blob.to_string(), format!("cannot read blob: {denied}"));
    assert_eq!(
        view.to_string(),
        format!("cannot read view 1: {interrupted}")
    );
}
