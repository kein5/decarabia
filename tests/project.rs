use decarabia::{
    integrity::Sha256Digest,
    resolve::project::{ProjectError::*, parse},
};

const INPUT: &str = r#"schema_version = 1
[project]
id = "io.github.example.voice-app"

[[requirements]]
id = "demo/ja-asr"
version = "^1.0"
variant = "onnx-cpu"

[[requirements]]
id = "demo/ja-asr"
version = "<1.3.0"
variant = "onnx-cpu"
"#;

#[test]
fn preserves_repeated_constraints_and_hashes_exact_project_bytes() {
    let project = parse(INPUT.as_bytes()).unwrap();
    assert_eq!(project.id, "io.github.example.voice-app");
    assert_eq!(project.requirements.len(), 2);
    assert_eq!(project.requirements[0].id.to_string(), "demo/ja-asr");
    assert_eq!(project.requirements[0].variant.to_string(), "onnx-cpu");
    assert_eq!(project.requirements[0].version, "^1.0");
    assert_eq!(project.requirements[1].version, "<1.3.0");
    assert_eq!(
        project.request_sha256,
        Sha256Digest::from_bytes(INPUT.as_bytes())
    );
    let edited = parse(format!("{INPUT}\n# comment").as_bytes()).unwrap();
    assert_eq!(project.requirements, edited.requirements);
    assert_ne!(project.request_sha256, edited.request_sha256);
}

#[test]
fn groups_interleaved_requests_by_package_without_losing_constraints() {
    let input = br#"schema_version = 1
project.id = "app"
requirements = [
    { id = "demo/tts", version = "^1.0", variant = "cpu" },
    { id = "demo/asr", version = "2.0.0", variant = "cpu" },
    { id = "demo/tts", version = "<1.3.0", variant = "gpu" },
]
"#;
    let project = parse(input).unwrap();
    let groups = project.requirements_by_id();
    let requests = &project.requirements;
    assert_eq!(
        groups.into_iter().collect::<Vec<_>>(),
        [
            (&requests[1].id, vec![&requests[1]]),
            (&requests[0].id, vec![&requests[0], &requests[2]]),
        ]
    );
}

#[test]
fn reports_the_failing_requirement_without_inventing_a_variant() {
    let (prefix, _) = INPUT.rsplit_once("[[requirements]]").unwrap();
    for (field, entry) in [
        ("id", "id = 'bad'"),
        ("version", "id = 'demo/logmel'\nversion = '  '"),
        ("variant", "id = 'demo/logmel'\nversion = '^1.0'"),
        (
            "variant",
            "id = 'demo/logmel'\nversion = '^1.0'\nvariant = 'bad/id'",
        ),
    ] {
        let input = format!("{prefix}[[requirements]]\n{entry}");
        assert_eq!(
            parse(input.as_bytes()),
            Err(InvalidField { index: 1, field })
        );
    }
}

#[test]
fn rejects_malformed_project_headers() {
    assert_eq!(parse(&[0xff]), Err(InvalidToml));
    assert_eq!(parse(b"["), Err(InvalidToml));
    assert_eq!(parse(b"schema_version = 2"), Err(UnsupportedSchema));
    assert_eq!(
        parse(b"schema_version = 1\nproject.id = ''"),
        Err(InvalidProjectId)
    );
    assert_eq!(
        parse(b"schema_version = 1\nproject.id = 'app'\nrequirements = {}"),
        Err(InvalidRequirements)
    );
}
