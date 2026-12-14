use decarabia::manifest::{InvalidVersion, PackageVersion};

#[test]
fn releases_round_trip_and_sort_numerically() {
    let releases = [
        "0.0.0",
        "1.0.3",
        "1.2.0",
        "1.2.9",
        "1.2.10",
        "1.9.0",
        "1.10.0",
        "2.0.0",
        "9.0.0",
        "10.0.0",
        "18446744073709551616.0.0",
    ];
    let mut versions: Vec<_> = releases
        .iter()
        .rev()
        .map(|s| s.parse::<PackageVersion>().unwrap())
        .collect();
    versions.sort();
    assert_eq!(
        versions.iter().map(ToString::to_string).collect::<Vec<_>>(),
        releases
    );
}

#[test]
fn rejects_noncanonical_releases_and_requirements() {
    for input in [
        "",
        "1",
        "1.0",
        "1.2.3.4",
        ".0.0",
        "0..0",
        "0.0.",
        "1.2.3.",
        "00.0.0",
        "1.02.3",
        "1.2.03",
        "v1.2.3",
        "1.2.3-rc.1",
        "1.2.3+build",
        "^1.0",
        ">=1.0.0",
        " 1.2.3",
        "1.2.3\n",
        "1.２.3",
        "-1.0.0",
        "1.+2.3",
    ] {
        assert_eq!(
            input.parse::<PackageVersion>(),
            Err(InvalidVersion),
            "{input:?}"
        );
    }
}
