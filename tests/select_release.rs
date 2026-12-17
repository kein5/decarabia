use decarabia::{
    manifest::PackageVersion,
    resolve::{Constraint::*, InvalidComparison, parse_comparisons, select_release},
};
use std::collections::BTreeSet;

fn version(s: &str) -> PackageVersion {
    s.parse().unwrap()
}

fn releases() -> BTreeSet<PackageVersion> {
    ["1.10.0", "2.0.0", "1.9.0", "1.0.0"].map(version).into()
}

#[test]
fn parsed_comparisons_include_or_exclude_releases_at_each_bound() {
    let available = releases();
    for (expression, expected) in [
        ("=1.9.0", Some("1.9.0")),
        ("=1.9.1", None),
        ("^1.0", Some("1.10.0")),
        ("^1.0, <1.10.0", Some("1.9.0")),
        (" >= 1.10.0 , < 2.0.0 ", Some("1.10.0")),
        (">1.10.0,<2.0.0", None),
        (">1.9.0,<=1.10.0", Some("1.10.0")),
        (">=1.10.0,<=1.9.0", None),
    ] {
        let bounds = parse_comparisons(expression).unwrap();
        assert_eq!(
            select_release(&available, &bounds, None),
            expected.map(version).as_ref(),
            "{expression:?}"
        );
    }
}

#[test]
fn caret_ranges_include_the_minimum_and_exclude_the_next_incompatible_version() {
    for (expression, minimum, limit) in [
        ("^1.9.0", "1.9.0", "2.0.0"),
        ("^0", "0.0.0", "1.0.0"),
        ("^0.0", "0.0.0", "0.1.0"),
        ("^0.0.0", "0.0.0", "0.0.1"),
        ("^0.2.3", "0.2.3", "0.3.0"),
        ("^ 0.0.19", "0.0.19", "0.0.20"),
        (
            "^99999999999999999999",
            "99999999999999999999.0.0",
            "100000000000000000000.0.0",
        ),
    ] {
        assert_eq!(
            parse_comparisons(expression),
            Ok(vec![AtLeast(version(minimum)), Less(version(limit))]),
            "{expression:?}"
        );
    }
}

#[test]
fn reports_the_zero_based_index_of_the_first_invalid_comparison() {
    for (expression, index) in [
        ("", 0),
        (",<2.0.0", 0),
        (">1.0.0, ,<2.0.0", 1),
        (">1.0.0,<2.0.0,", 2),
        ("1.9.0", 0),
        ("^", 0),
        ("^1.", 0),
        ("^1..2", 0),
        ("^1.2.3.4", 0),
        ("^1.0, ^0.01", 1),
        ("^1.*", 0),
        ("^1.0.0-alpha", 0),
        ("^1.0.0+build", 0),
        ("<=", 0),
        (">=1.9", 0),
        (">1.0.0,==1.9.0,<2", 1),
        ("=1.9.0-alpha", 0),
    ] {
        assert_eq!(
            parse_comparisons(expression),
            Err(InvalidComparison(index)),
            "{expression:?}"
        );
    }
}

#[test]
fn chooses_the_highest_numeric_release_meeting_every_bound() {
    let available = releases();
    let mut bounds = [AtLeast(version("1.9.0")), Less(version("2.0.0"))];
    for _ in 0..2 {
        assert_eq!(
            select_release(&available, &bounds, None),
            Some(&version("1.10.0"))
        );
        bounds.reverse();
    }
    let bounds = [Greater(version("1.0.0")), AtMost(version("1.9.0"))];
    assert_eq!(
        select_release(&available, &bounds, None),
        Some(&version("1.9.0"))
    );
    assert_eq!(
        select_release(&available, &[], None),
        Some(&version("2.0.0"))
    );
}

#[test]
fn exact_pins_and_conflicts_never_fall_back_to_an_unrequested_version() {
    let available = releases();
    let pin = Exact(version("1.0.0"));
    assert_eq!(
        select_release(&available, std::slice::from_ref(&pin), None),
        Some(&version("1.0.0"))
    );
    assert_eq!(
        select_release(&available, &[pin, Greater(version("1.0.0"))], None),
        None
    );
    assert_eq!(
        select_release(&available, &[Exact(version("1.1.0"))], None),
        None
    );
    assert_eq!(select_release(&BTreeSet::new(), &[], None), None);
}

#[test]
fn late_constraints_neither_upgrade_nor_backtrack() {
    let available = releases();
    let selected = version("1.10.0");
    assert_eq!(
        select_release(&available, &[AtLeast(selected.clone())], Some(&selected)),
        Some(&selected)
    );
    assert_eq!(
        select_release(&available, &[Less(selected.clone())], Some(&selected)),
        None
    );
    assert_eq!(
        select_release(&available, &[], Some(&version("1.1.0"))),
        None
    );
}
