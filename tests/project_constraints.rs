use decarabia::resolve::{
    parse_comparisons,
    project::{InvalidRequirementVersion, parse},
    select_release,
};

const INPUT: &str = r#"schema_version = 1
project.id = "app"
requirements = [
    { id = "demo/asr", version = "^1.0", variant = "cpu" },
    { id = "demo/asr", version = ">=1.1.0, <1.3.0", variant = "cpu" },
]
"#;

#[test]
fn repeated_requests_supply_all_bounds_for_release_selection() {
    let project = parse(INPUT.as_bytes()).unwrap();
    let groups = project.version_constraints().unwrap();
    assert_eq!(groups.len(), 2);
    let available = ["1.0.0", "1.2.0", "1.3.0", "2.0.0"]
        .map(|s| s.parse().unwrap())
        .into();
    assert_eq!(
        select_release(&available, &groups[0], None),
        Some(&"1.3.0".parse().unwrap())
    );
    let bounds = groups.into_iter().flatten().collect::<Vec<_>>();
    assert_eq!(
        select_release(&available, &bounds, None),
        Some(&"1.2.0".parse().unwrap())
    );
}

#[test]
fn invalid_comparisons_identify_both_input_positions() {
    let input = INPUT.replace("<1.3.0", "<1.3.0, <bad");
    let project = parse(input.as_bytes()).unwrap();
    let expected = InvalidRequirementVersion {
        requirement: 1,
        comparison: 2,
    };
    assert_eq!(project.version_constraints().unwrap_err(), expected);
    assert_eq!(project.constraints_by_target().unwrap_err(), expected);
}

#[test]
fn release_selection_combines_only_matching_package_and_variant_requests() {
    let input = br#"schema_version = 1
project.id = "app"
requirements = [
    { id = "demo/asr", version = "^1.0", variant = "cpu" },
    { id = "demo/tts", version = "=2.0.0", variant = "cpu" },
    { id = "demo/asr", version = "=3.0.0", variant = "gpu" },
    { id = "demo/asr", version = "<1.3.0", variant = "cpu" },
]
"#;
    let project = parse(input).unwrap();
    let targets = project.constraints_by_target().unwrap();
    assert_eq!(targets.len(), 3);
    let first = &project.requirements[0];
    assert_eq!(
        targets[&(&first.id, &first.variant)],
        parse_comparisons("^1.0, <1.3.0").unwrap()
    );
    let available = ["1.2.0", "1.3.0", "2.0.0", "3.0.0"]
        .map(|s| s.parse().unwrap())
        .into();
    for (index, expected) in [(0, "1.2.0"), (1, "2.0.0"), (2, "3.0.0")] {
        let request = &project.requirements[index];
        let bounds = &targets[&(&request.id, &request.variant)];
        assert_eq!(
            select_release(&available, bounds, None),
            Some(&expected.parse().unwrap())
        );
    }
}
