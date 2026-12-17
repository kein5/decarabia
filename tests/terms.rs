use decarabia::{
    integrity::Sha256Digest,
    terms::{
        ConsentKey, LicenseTerms, Redistribution, Scope, TextError, diff_terms, missing_approvals,
    },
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
    let plan = [asr(), dependency, file.clone(), asr(), file.clone()];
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

#[test]
fn verifies_original_text_even_without_an_acceptance_prompt() {
    let mut terms = asr().terms;
    terms.requires_acceptance = false;
    terms.redistribution = Redistribution::Unknown;
    let original = "  条件\r\n";
    terms.text_sha256 = Sha256Digest::from_bytes(original.as_bytes());
    assert_eq!(terms.verified_utf8_text(original.as_bytes()), Ok(original));
    for changed in ["  条件\n".as_bytes(), "条件\r\n".as_bytes(), &[0xff]] {
        assert_eq!(
            terms.verified_utf8_text(changed),
            Err(TextError::DigestMismatch)
        );
    }
}

#[test]
fn a_utf8_bom_does_not_count_as_license_text() {
    let mut terms = asr().terms;
    for text in ["\u{feff}", "\u{feff} \r\n"] {
        terms.text_sha256 = Sha256Digest::from_bytes(text.as_bytes());
        assert_eq!(
            terms.verified_utf8_text(text.as_bytes()),
            Err(TextError::Missing)
        );
    }

    let original = "\u{feff}条件\r\n";
    terms.text_sha256 = Sha256Digest::from_bytes(original.as_bytes());
    assert_eq!(terms.verified_utf8_text(original.as_bytes()), Ok(original));
    assert_eq!(
        terms.verified_utf8_text("条件\r\n".as_bytes()),
        Err(TextError::DigestMismatch)
    );
}

#[test]
fn a_matching_digest_cannot_supply_missing_or_undecodable_text() {
    let mut terms = asr().terms;
    for bytes in [b"".as_slice(), b" \t\r\n"] {
        terms.text_sha256 = Sha256Digest::from_bytes(bytes);
        assert_eq!(terms.verified_utf8_text(bytes), Err(TextError::Missing));
    }
    terms.text_sha256 = Sha256Digest::from_bytes(&[0xff]);
    assert_eq!(
        terms.verified_utf8_text(&[0xff]),
        Err(TextError::InvalidUtf8)
    );
}

#[test]
fn dropping_acceptance_still_requires_update_review() {
    let previous = [asr()];
    let mut candidate = previous.clone();
    candidate[0].terms.requires_acceptance = false;
    assert!(missing_approvals(&candidate, &HashSet::new()).is_empty());
    let diff = diff_terms(&previous, &candidate);
    assert!(!diff.is_empty());
    assert_eq!(diff.removed, [&previous[0]]);
    assert_eq!(diff.added, [&candidate[0]]);
}

#[test]
fn update_diff_preserves_each_plan_order_and_ignores_repeated_references() {
    let file = ConsentKey {
        scope: Scope::File("asr/model.onnx".parse().unwrap()),
        ..asr()
    };
    let mut dependency = asr();
    dependency.package = "demo/logmel".parse().unwrap();
    dependency.terms.requires_acceptance = false;
    let previous = [asr(), file.clone(), dependency.clone(), file.clone()];
    let mut candidate = [dependency.clone(), file, asr(), dependency];
    assert!(diff_terms(&previous, &candidate).is_empty());

    candidate[0].terms.redistribution = Redistribution::Unknown;
    candidate[3] = candidate[0].clone();
    candidate[1].scope = Scope::File("asr/config.json".parse().unwrap());
    let diff = diff_terms(&previous, &candidate);
    assert_eq!(diff.removed, [&previous[1], &previous[2]]);
    assert_eq!(diff.added, [&candidate[0], &candidate[1]]);
}

#[test]
fn additions_and_removals_do_not_need_a_matching_counterpart() {
    let plan = [asr()];
    let removed = diff_terms(&plan, &[]);
    assert!(!removed.is_empty());
    assert_eq!(removed.removed, [&plan[0]]);
    assert!(removed.added.is_empty());
    let added = diff_terms(&[], &plan);
    assert!(!added.is_empty());
    assert!(added.removed.is_empty());
    assert_eq!(added.added, [&plan[0]]);
}
