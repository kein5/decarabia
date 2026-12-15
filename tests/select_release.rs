use decarabia::{
    manifest::PackageVersion,
    resolve::{Constraint::*, select_release},
};
use std::collections::BTreeSet;

fn version(s: &str) -> PackageVersion {
    s.parse().unwrap()
}

fn releases() -> BTreeSet<PackageVersion> {
    ["1.10.0", "2.0.0", "1.9.0", "1.0.0"].map(version).into()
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
