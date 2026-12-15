use decarabia::resume::{ContentRange, Recovery, ResponseAction::*, recover};
use std::num::NonZeroU64;

const TAG: &[u8] = b"\"original\"";
const RANGE: ContentRange = ContentRange {
    start: 40,
    end: 99,
    total: 100,
};

#[test]
fn append_only_matching_bytes_of_the_same_representation() {
    let size = NonZeroU64::new(100).unwrap();
    let request = recover(size, 40, 40, Some(TAG));
    let action = |tag, range, received| request.response_action(size, 206, tag, range, received);
    assert_eq!(action(Some(TAG), Some(RANGE), 60), Append);
    assert_eq!(
        action(Some(TAG), Some(ContentRange { end: 40, ..RANGE }), 1),
        Append
    );
    for tag in [None, Some(b"\"new\"".as_slice()), Some(b"W/\"original\"")] {
        assert_eq!(action(tag, Some(RANGE), 60), RetryFull);
    }
    for range in [
        None,
        Some(ContentRange { start: 39, ..RANGE }),
        Some(ContentRange {
            total: 101,
            ..RANGE
        }),
        Some(ContentRange { end: 39, ..RANGE }),
        Some(ContentRange { end: 100, ..RANGE }),
        Some(ContentRange {
            end: u64::MAX,
            ..RANGE
        }),
    ] {
        assert_eq!(action(Some(TAG), range, 60), RetryFull);
    }
    assert_eq!(action(Some(TAG), Some(RANGE), 59), RetryFull);
    assert_eq!(action(Some(TAG), Some(RANGE), 61), Reject);
}

#[test]
fn full_responses_replace_and_errors_never_append() {
    let size = NonZeroU64::new(100).unwrap();
    let request = recover(size, 40, 40, Some(TAG));
    let action = |status, received| request.response_action(size, status, None, None, received);
    assert_eq!(action(200, 100), Replace);
    assert_eq!(action(200, 60), Reject);
    assert_eq!(action(200, 101), Reject);
    assert_eq!(action(416, 0), RetryFull);
    assert_eq!(action(503, 0), Reject);
    for other in [Recovery::Restart, Recovery::Verify] {
        assert_eq!(other.response_action(size, 416, None, None, 0), Reject);
    }
}
