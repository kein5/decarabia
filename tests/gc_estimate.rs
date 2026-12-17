use decarabia::{
    integrity::Sha256Digest,
    store::references::{GcEstimate, Kind, MissingNode, Node, Root, estimate_gc},
};
use std::collections::HashMap;

#[test]
fn releasing_a_generation_keeps_shared_blobs_and_live_views() {
    let shared = Sha256Digest::from_bytes(b"shared");
    let old = Sha256Digest::from_bytes(b"old");
    let nodes = HashMap::from([
        (
            "pending",
            Node {
                files: vec![],
                dependencies: vec!["frontend"],
            },
        ),
        (
            "previous",
            Node {
                files: vec![shared.clone()],
                dependencies: vec!["old-package"],
            },
        ),
        (
            "old-package",
            Node {
                files: vec![],
                dependencies: vec!["old-model"],
            },
        ),
        (
            "old-model",
            Node {
                files: vec![old.clone()],
                dependencies: vec![],
            },
        ),
        (
            "current",
            Node {
                files: vec![],
                dependencies: vec!["frontend"],
            },
        ),
        (
            "frontend",
            Node {
                files: vec![shared.clone()],
                dependencies: vec![],
            },
        ),
    ]);
    let views = HashMap::from([("previous", 9), ("current", 6)]);
    let blobs = HashMap::from([(shared, 6), (old, 3)]);
    let active = Root {
        owner: "app",
        kind: Kind::Installation,
        target: "current",
    };
    let lease = Root {
        kind: Kind::Lease,
        target: "previous",
        ..active
    };
    assert_eq!(
        estimate_gc(&nodes, &[active, lease], &views, &blobs),
        Ok(GcEstimate::default())
    );
    assert_eq!(
        estimate_gc(&nodes, &[active], &views, &blobs),
        Ok(GcEstimate {
            view_bytes: 9,
            blob_bytes: 3
        })
    );
    let job = Root {
        kind: Kind::Job,
        target: "pending",
        ..active
    };
    let pin = Root {
        kind: Kind::Pin,
        ..lease
    };
    assert_eq!(
        estimate_gc(&nodes, &[pin, job], &views, &blobs),
        Ok(GcEstimate {
            view_bytes: 6,
            blob_bytes: 0
        })
    );
    assert_eq!(
        estimate_gc(&nodes, &[job], &views, &blobs),
        Ok(GcEstimate {
            view_bytes: 15,
            blob_bytes: 3
        })
    );
    assert_eq!(
        estimate_gc(&nodes, &[], &views, &blobs),
        Ok(GcEstimate {
            view_bytes: 15,
            blob_bytes: 9
        })
    );
}

#[test]
fn unknown_views_and_dangling_jobs_invalidate_the_estimate() {
    let nodes = HashMap::from([(
        "job",
        Node {
            files: vec![],
            dependencies: vec!["missing"],
        },
    )]);
    let job = Root {
        owner: "app",
        kind: Kind::Job,
        target: "job",
    };
    let blobs = HashMap::new();
    assert_eq!(
        estimate_gc(&nodes, &[job], &HashMap::new(), &blobs),
        Err(MissingNode("missing".into()))
    );
    assert_eq!(
        estimate_gc(&nodes, &[], &HashMap::from([("unknown", 10)]), &blobs),
        Err(MissingNode("unknown".into()))
    );
}

#[test]
fn logical_totals_can_exceed_one_file_size_counter() {
    let nodes = HashMap::from([("a", Node::default()), ("b", Node::default())]);
    let views = HashMap::from([("a", u64::MAX), ("b", 1)]);
    let blobs = HashMap::from([
        (Sha256Digest::from_bytes(b"a"), u64::MAX),
        (Sha256Digest::from_bytes(b"b"), 1),
    ]);
    let total = u128::from(u64::MAX) + 1;
    assert_eq!(
        estimate_gc(&nodes, &[], &views, &blobs),
        Ok(GcEstimate {
            view_bytes: total,
            blob_bytes: total
        })
    );
}
