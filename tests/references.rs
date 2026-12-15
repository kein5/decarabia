use decarabia::{
    integrity::Sha256Digest,
    store::references::{Kind::*, MissingNode, Node, Root, blob_counts},
};
use std::collections::HashMap;

#[test]
fn removing_an_installation_preserves_other_users_of_the_same_blob() {
    let shared = Sha256Digest::from_bytes(b"frontend");
    let weights = Sha256Digest::from_bytes(b"weights");
    let nodes = HashMap::from([
        (
            "asr",
            Node {
                files: vec![weights.clone(), shared.clone()],
                dependencies: vec!["logmel", "another"],
            },
        ),
        (
            "another",
            Node {
                files: vec![],
                dependencies: vec!["logmel"],
            },
        ),
        (
            "logmel",
            Node {
                files: vec![shared.clone()],
                dependencies: vec![],
            },
        ),
    ]);
    let a = Root {
        owner: "a",
        kind: Installation,
        target: "asr",
    };
    let b = Root {
        owner: "b",
        kind: Installation,
        target: "logmel",
    };
    let lease = Root { kind: Lease, ..a };
    let second_owner = Root { owner: "b", ..a };
    let second_target = Root {
        target: "logmel",
        ..a
    };
    assert_eq!(
        blob_counts(&nodes, &[a, second_owner, second_target]).unwrap()[&shared],
        3
    );
    let counts = blob_counts(&nodes, &[a, b, a]).unwrap();
    assert_eq!(counts[&shared], 2);
    assert_eq!(counts[&weights], 1);
    assert_eq!(blob_counts(&nodes, &[a, b, lease]).unwrap()[&shared], 3);
    let running = blob_counts(&nodes, &[b, lease]).unwrap();
    assert_eq!(running[&shared], 2);
    assert_eq!(running[&weights], 1);
    assert_eq!(
        blob_counts(&nodes, &[b]).unwrap(),
        HashMap::from([(&shared, 1)])
    );
}

#[test]
fn pins_and_jobs_count_separately_and_repeated_edges_terminate() {
    let digest = Sha256Digest::from_bytes(b"data");
    let nodes = HashMap::from([(
        "a",
        Node {
            files: vec![digest.clone()],
            dependencies: vec!["a"],
        },
    )]);
    let pin = Root {
        owner: "app",
        kind: Pin,
        target: "a",
    };
    let job = Root { kind: Job, ..pin };
    assert_eq!(blob_counts(&nodes, &[pin, job]).unwrap()[&digest], 2);
    assert!(blob_counts(&nodes, &[]).unwrap().is_empty());
}

#[test]
fn dangling_roots_and_dependencies_never_return_partial_counts() {
    let nodes = HashMap::from([(
        "a",
        Node {
            files: vec![Sha256Digest::from_bytes(b"data")],
            dependencies: vec!["missing"],
        },
    )]);
    for target in ["missing", "a"] {
        let root = Root {
            owner: "app",
            kind: Installation,
            target,
        };
        assert_eq!(
            blob_counts(&nodes, &[root]),
            Err(MissingNode("missing".into()))
        );
    }
}
