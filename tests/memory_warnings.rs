use decarabia::platform::{MemoryKind, MemoryMiB, MemoryWarning};

#[test]
fn memory_warnings_report_each_exceeded_estimate_in_mib() {
    let estimate = MemoryMiB {
        ram: Some(512),
        vram: Some(128),
    };
    let available = MemoryMiB {
        ram: Some(511),
        vram: Some(0),
    };
    assert_eq!(
        estimate.warnings(available),
        [
            MemoryWarning {
                kind: MemoryKind::Ram,
                estimated_mib: 512,
                available_mib: 511
            },
            MemoryWarning {
                kind: MemoryKind::Vram,
                estimated_mib: 128,
                available_mib: 0
            },
        ]
    );
    assert!(estimate.warnings(estimate).is_empty());
}

#[test]
fn missing_measurements_do_not_imply_zero_memory() {
    let estimate = MemoryMiB {
        ram: Some(512),
        vram: None,
    };
    let available = MemoryMiB {
        ram: None,
        vram: Some(0),
    };
    assert!(estimate.warnings(available).is_empty());
    let with_vram = MemoryMiB {
        vram: Some(64),
        ..estimate
    };
    assert_eq!(
        with_vram.warnings(available),
        [MemoryWarning {
            kind: MemoryKind::Vram,
            estimated_mib: 64,
            available_mib: 0,
        }]
    );
}
