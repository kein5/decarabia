use decarabia::resolve::{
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
    assert_eq!(
        project.version_constraints(),
        Err(InvalidRequirementVersion {
            requirement: 1,
            comparison: 2
        })
    );
}
