use decarabia::{
    capacity::{Checkpoint, EstimateError, RESERVE, estimate, estimate_transfer},
    integrity::Sha256Digest,
};
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU64,
};

fn digest(digit: &str) -> Sha256Digest {
    digit.repeat(64).parse().unwrap()
}

fn size(bytes: u64) -> NonZeroU64 {
    NonZeroU64::new(bytes).unwrap()
}

#[test]
fn design_example_and_concurrent_reservations() {
    let (weights, config, frontend) = (digest("1"), digest("2"), digest("3"));
    let files = [
        (&weights, size(104_857_600)),
        (&config, size(4096)),
        (&frontend, size(2_097_152)),
    ];
    let first = estimate(files, &HashSet::new()).unwrap();
    assert_eq!(first.required, 281_026_560);
    assert!(first.fits(281_026_570, 10));
    assert!(!first.fits(281_026_570, 11));
    assert!(!first.fits(0, u64::MAX));
    let cached = estimate(files, &HashSet::from([frontend.clone()])).unwrap();
    assert_eq!(cached.required, first.required - 2_097_152);
    assert_eq!(cached.view_copies, 106_958_848);
}

#[test]
fn two_destinations_share_only_the_blob() {
    let a = digest("a");
    let b = a.clone();
    let files = [(&a, size(42)), (&b, size(42))];
    let plan = estimate(files, &HashSet::new()).unwrap();
    assert_eq!(plan.missing_blobs, 42);
    assert_eq!(plan.view_copies, 84);
    assert_eq!(plan.required, RESERVE + 126);
    assert_eq!(
        estimate(files, &HashSet::from([a.clone()]))
            .unwrap()
            .required,
        RESERVE + 84
    );
}

#[test]
fn inconsistent_metadata_and_overflow_cannot_underestimate_space() {
    let a = digest("a");
    let verified = HashSet::from([a.clone()]);
    assert_eq!(
        estimate([(&a, size(1)), (&a, size(2))], &verified),
        Err(EstimateError::ConflictingSizes)
    );
    for files in [vec![(&a, NonZeroU64::MAX)], vec![(&a, NonZeroU64::MAX); 2]] {
        for cached in [&HashSet::new(), &verified] {
            assert_eq!(
                estimate(files.clone(), cached),
                Err(EstimateError::Overflow)
            );
        }
    }
}

#[test]
fn transfer_counts_only_unique_remaining_bytes_without_reducing_reservations() {
    let (a, b, c) = (digest("a"), digest("b"), digest("c"));
    let files = [
        (&a, size(100)),
        (&a, size(100)),
        (&b, size(30)),
        (&c, size(10)),
    ];
    let verified = HashSet::from([b.clone()]);
    let checkpoint = Checkpoint {
        committed: 40,
        on_disk: 55,
        etag: Some(b"\"v1\""),
    };
    for (progress, expected) in [
        (checkpoint, 70),
        (
            Checkpoint {
                on_disk: 39,
                ..checkpoint
            },
            110,
        ),
        (
            Checkpoint {
                etag: Some(b"W/\"v1\""),
                ..checkpoint
            },
            110,
        ),
        (
            Checkpoint {
                committed: 100,
                on_disk: 100,
                etag: None,
            },
            10,
        ),
    ] {
        let checkpoints = HashMap::from([(a.clone(), progress)]);
        assert_eq!(
            estimate_transfer(files, &verified, &checkpoints),
            Ok(expected)
        );
    }
    assert_eq!(estimate(files, &verified).unwrap().required, RESERVE + 350);
}

#[test]
fn transfer_rejects_size_conflicts_even_for_cached_files_and_checks_overflow() {
    let (a, b) = (digest("a"), digest("b"));
    let checkpoints = HashMap::new();
    assert_eq!(
        estimate_transfer(
            [(&a, size(1)), (&a, size(2))],
            &HashSet::from([a.clone()]),
            &checkpoints
        ),
        Err(EstimateError::ConflictingSizes)
    );
    assert_eq!(
        estimate_transfer(
            [(&a, NonZeroU64::MAX), (&b, size(1))],
            &HashSet::new(),
            &checkpoints
        ),
        Err(EstimateError::Overflow)
    );
}
