use std::process::Command;

#[test]
fn help_and_version_are_available() {
    for (flag, expected) in [
        ("--help", "Usage: deca"),
        ("--version", concat!("deca ", env!("CARGO_PKG_VERSION"))),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_deca"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains(expected));
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn invalid_invocations_report_input_error() {
    for args in [&[][..], &["unknown"], &["--help", "extra"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_deca"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}
