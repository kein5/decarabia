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

#[test]
fn parsed_ranges_feed_the_resume_decision() {
    let size = NonZeroU64::new(100).unwrap();
    let request = recover(size, 40, 40, Some(TAG));
    for value in ["bytes 40-99/100", "BYTES 040-099/0100"] {
        let range = ContentRange::parse(value);
        assert_eq!(range, Some(RANGE));
        assert_eq!(
            request.response_action(size, 206, Some(TAG), range, 60),
            Append
        );
    }
    assert_eq!(
        ContentRange::parse("bytes 0-0/1"),
        Some(ContentRange {
            start: 0,
            end: 0,
            total: 1
        })
    );
    let wrong_total = ContentRange::parse("bytes 40-99/101");
    assert!(wrong_total.is_some());
    assert_eq!(
        request.response_action(size, 206, Some(TAG), wrong_total, 60),
        RetryFull
    );
}

#[test]
fn malformed_or_unbounded_ranges_cannot_authorize_an_append() {
    let size = NonZeroU64::new(100).unwrap();
    let request = recover(size, 40, 40, Some(TAG));
    for value in [
        "",
        "items 40-99/100",
        "bytes */100",
        "bytes 40-99/*",
        "bytes 40-39/100",
        "bytes 40-100/100",
        "bytes 0-0/0",
        "bytes 40-99/18446744073709551616",
        "bytes +40-99/100",
        "bytes 40-+99/100",
        "bytes 40-99/+100",
        "bytes 40-99/",
        "bytes -99/100",
        "bytes 40-/100",
        "bytes 40-99/100, bytes 40-99/100",
        "bytes 40-99/100\r\n",
        "bytes  40-99/100",
    ] {
        let range = ContentRange::parse(value);
        assert_eq!(range, None, "{value:?}");
        assert_eq!(
            request.response_action(size, 206, Some(TAG), range, 60),
            RetryFull
        );
    }
}

#[test]
fn only_one_byte_can_complete_a_maximum_size_download() {
    let size = NonZeroU64::MAX;
    let last = u64::MAX - 1;
    let request = recover(size, last, last, Some(TAG));
    let range = ContentRange::parse(&format!("bytes {last}-{last}/{size}"));
    let action = |received| request.response_action(size, 206, Some(TAG), range, received);

    assert_eq!(action(0), RetryFull);
    assert_eq!(action(1), Append);
    assert_eq!(action(2), Reject);
}
