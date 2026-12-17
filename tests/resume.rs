use decarabia::resume::{Recovery, disconnect_retry_delay, recover};
use std::{num::NonZeroU64, time::Duration};

const TAG: &[u8] = b"\"v1\"";

#[test]
fn ignores_uncommitted_tail_and_restarts_on_missing_bytes() {
    let expected = NonZeroU64::new(100).unwrap();
    for actual in [40, 42, 100, 102] {
        assert_eq!(
            recover(expected, 40, actual, Some(TAG)),
            Recovery::Resume {
                offset: NonZeroU64::new(40).unwrap(),
                if_range: TAG
            }
        );
    }
    for (committed, actual) in [(0, 0), (0, 40), (40, 39), (100, 99), (101, 101)] {
        assert_eq!(
            recover(expected, committed, actual, Some(TAG)),
            Recovery::Restart
        );
    }
}

#[test]
fn fully_committed_files_need_local_verification_even_without_etag() {
    let expected = NonZeroU64::new(100).unwrap();
    for actual in [100, 102] {
        assert_eq!(recover(expected, 100, actual, None), Recovery::Verify);
    }
}

#[test]
fn partial_resume_requires_a_single_strong_entity_tag() {
    let expected = NonZeroU64::new(100).unwrap();
    assert_eq!(recover(expected, 1, 1, None), Recovery::Restart);
    for bad in [
        "",
        "v1",
        "W/\"v1\"",
        "\"",
        "\"x\"y\"",
        "\"x y\"",
        "\"a\r\nb\"",
        "\"a\x7f\"",
        "\"a\",\"b\"",
    ] {
        assert_eq!(
            recover(expected, 1, 1, Some(bad.as_bytes())),
            Recovery::Restart
        );
    }
    for good in [b"\"\"".as_slice(), b"\"\x80\"", TAG] {
        assert_eq!(
            recover(expected, 1, 1, Some(good)),
            Recovery::Resume {
                offset: NonZeroU64::MIN,
                if_range: good
            }
        );
    }
}

#[test]
fn disconnects_allow_three_retries_before_interruption() {
    assert_eq!(disconnect_retry_delay(0), Some(Duration::from_secs(1)));
    assert_eq!(disconnect_retry_delay(1), Some(Duration::from_secs(2)));
    assert_eq!(disconnect_retry_delay(2), Some(Duration::from_secs(4)));
    assert_eq!(disconnect_retry_delay(3), None);
    assert_eq!(disconnect_retry_delay(usize::MAX), None);
}
