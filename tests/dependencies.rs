use decarabia::{
    manifest::PackageId,
    resolve::{Dependencies, DependencyError, validate_dependencies},
};
use std::collections::{BTreeMap, BTreeSet};

fn id(name: &str) -> PackageId {
    format!("demo/{name}").parse().unwrap()
}

fn edges<const N: usize>(items: [(&str, &str); N]) -> BTreeMap<String, PackageId> {
    items
        .into_iter()
        .map(|(role, name)| (role.to_string(), id(name)))
        .collect()
}

#[test]
fn distinguishes_shared_dependencies_from_cycles() {
    let roots = BTreeSet::from([id("asr"), id("logmel")]);
    let mut graph = Dependencies::from([
        (id("asr"), edges([("frontend", "logmel"), ("extra", "aux")])),
        (id("aux"), edges([("features", "logmel")])),
        (id("logmel"), edges([])),
        (id("unused"), edges([("self", "unused")])),
    ]);
    assert_eq!(validate_dependencies(&roots, &graph), Ok(()));
    graph.insert(id("logmel"), edges([("back", "aux")]));
    let error = validate_dependencies(&roots, &graph).unwrap_err();
    assert_eq!(
        error,
        DependencyError::Cycle(vec![id("asr"), id("aux"), id("logmel"), id("aux")])
    );
    assert_eq!(
        error.to_string(),
        "dependency cycle: demo/asr -> demo/aux -> demo/logmel -> demo/aux"
    );
}

#[test]
fn missing_targets_include_the_request_path_in_role_order() {
    let roots = BTreeSet::from([id("asr")]);
    let mut graph = Dependencies::new();
    assert_eq!(
        validate_dependencies(&roots, &graph),
        Err(DependencyError::Missing(vec![id("asr")]))
    );
    graph.insert(id("asr"), edges([("z", "aaa"), ("frontend", "logmel")]));
    assert_eq!(
        validate_dependencies(&roots, &graph),
        Err(DependencyError::Missing(vec![id("asr"), id("logmel")]))
    );
    graph.insert(id("asr"), edges([("self", "asr")]));
    assert_eq!(
        validate_dependencies(&roots, &graph),
        Err(DependencyError::Cycle(vec![id("asr"), id("asr")]))
    );
}

#[test]
fn long_chains_do_not_require_recursive_calls() {
    let mut graph = Dependencies::new();
    for i in 0..10000 {
        graph.insert(id(&i.to_string()), edges([("next", &(i + 1).to_string())]));
    }
    graph.insert(id("10000"), edges([]));
    assert_eq!(
        validate_dependencies(&BTreeSet::from([id("0")]), &graph),
        Ok(())
    );
}

#[test]
fn a_valid_root_does_not_hide_failures_in_later_roots() {
    let roots = BTreeSet::from([id("tts"), id("asr"), id("ocr")]);
    let graph = Dependencies::from([
        (id("asr"), edges([("frontend", "logmel")])),
        (id("logmel"), edges([])),
        (id("ocr"), edges([("decoder", "text")])),
        (id("tts"), edges([("self", "tts")])),
    ]);

    assert_eq!(
        validate_dependencies(&roots, &graph),
        Err(DependencyError::Missing(vec![id("ocr"), id("text")]))
    );
}
