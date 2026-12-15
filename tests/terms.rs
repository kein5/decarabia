use decarabia::{
    integrity::Sha256Digest,
    terms::{ConsentKey, LicenseTerms, Redistribution, Scope, missing_approvals},
};
use std::collections::HashSet;

fn asr() -> ConsentKey {
    ConsentKey {
        user: "alice".into(),
        catalog: "demo-catalog".into(),
        package: "demo/ja-asr".parse().unwrap(),
        version: "1.2.0".parse().unwrap(),
        variant: "onnx-cpu".parse().unwrap(),
        scope: Scope::Package,
        terms: LicenseTerms {
            expression: "LicenseRef-Demo-ASR".into(),
            url: "https://example.org/asr/terms-v2.txt".into(),
            text_sha256: Sha256Digest::from_bytes(include_bytes!("fixtures/demo/terms/ja-asr.txt")),
            requires_acceptance: true,
            redistribution: Redistribution::Denied,
        },
    }
}

#[test]
fn approval_does_not_cross_users_releases_scopes_or_term_changes() {
    let original = asr();
    let approved = HashSet::from([original.clone()]);
    let mut changed = vec![original.clone(); 10];
    changed[0].user = "bob".into();
    changed[1].catalog = "other".into();
    changed[2].package = "demo/other".parse().unwrap();
    changed[3].version = "1.2.1".parse().unwrap();
    changed[4].variant = "onnx-gpu".parse().unwrap();
    changed[5].scope = Scope::File("asr/config.json".parse().unwrap());
    changed[6].terms.expression = "LicenseRef-Other".into();
    changed[7].terms.url.push_str(".new");
    changed[8].terms.text_sha256 = Sha256Digest::from_bytes(b"updated");
    changed[9].terms.redistribution = Redistribution::Unknown;
    assert_eq!(
        missing_approvals(&changed, &approved),
        changed.iter().collect::<Vec<_>>()
    );
    assert!(missing_approvals(&[original], &approved).is_empty());
}

#[test]
fn file_and_parent_approvals_remain_independent_of_optional_dependency_terms() {
    let mut dependency = asr();
    dependency.package = "demo/logmel".parse().unwrap();
    dependency.terms.requires_acceptance = false;
    dependency.terms.redistribution = Redistribution::Unknown;
    let file = ConsentKey {
        scope: Scope::File("asr/model.onnx".parse().unwrap()),
        ..asr()
    };
    let plan = [asr(), dependency, file.clone()];
    assert_eq!(
        missing_approvals(&plan, &HashSet::new()),
        [&plan[0], &plan[2]]
    );
    assert_eq!(missing_approvals(&plan, &HashSet::from([file])), [&plan[0]]);
    assert_eq!(
        missing_approvals(&plan, &HashSet::from([asr()])),
        [&plan[2]]
    );
    let mut old = asr();
    old.terms.requires_acceptance = false;
    assert_eq!(
        missing_approvals(&plan, &HashSet::from([old])),
        [&plan[0], &plan[2]]
    );
}
