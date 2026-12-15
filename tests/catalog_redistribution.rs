use decarabia::catalog::{ManifestPins, PinError};

const LOGMEL: &str = include_str!("fixtures/demo/catalog/logmel.toml");

#[test]
fn only_explicit_redistribution_values_can_be_pinned() {
    let (_, terms) = LOGMEL.split_once("[license]").unwrap();
    let (license, _) = terms.split_once("[[variants]]").unwrap();
    for value in ["", "Unknown", "unknown ", "allow", "deneid"] {
        let package = LOGMEL.replace("unknown", value);
        let file = license.replace("unknown", value);
        for input in [
            package,
            format!("{LOGMEL}\n[variants.artifacts.license]{file}"),
        ] {
            let mut pins = ManifestPins::default();
            assert_eq!(
                pins.pin(input.as_bytes()),
                Err(PinError::InvalidField {
                    section: "license",
                    field: "redistribution".into()
                }),
                "{value:?}"
            );
            assert!(pins.pin(LOGMEL.as_bytes()).is_ok());
        }
    }
}

#[test]
fn preserves_all_three_redistribution_states() {
    use decarabia::terms::Redistribution;
    for (value, status) in [
        ("allowed", Redistribution::Allowed),
        ("denied", Redistribution::Denied),
        ("unknown", Redistribution::Unknown),
    ] {
        assert_eq!(Redistribution::parse(value), Some(status));
        let input = LOGMEL.replace("unknown", value);
        assert!(ManifestPins::default().pin(input.as_bytes()).is_ok());
    }
}
