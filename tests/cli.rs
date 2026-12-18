use std::process::Command;

#[test]
fn help_and_version_are_available() {
    for (flag, expected) in [
        ("--help", "Usage: decarabia"),
        (
            "--version",
            concat!("decarabia ", env!("CARGO_PKG_VERSION")),
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_decarabia"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().contains(expected));
        assert!(output.stderr.is_empty());
    }
}

#[cfg(any(unix, windows))]
#[test]
fn non_unicode_arguments_report_input_error_without_panicking() {
    use std::ffi::OsString;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStringExt;
    #[cfg(windows)]
    use std::os::windows::ffi::OsStringExt;

    #[cfg(unix)]
    let invalid = OsString::from_vec(vec![0xff]);
    #[cfg(windows)]
    let invalid = OsString::from_wide(&[0xd800]);

    for prefix in [None, Some("--help")] {
        let output = Command::new(env!("CARGO_BIN_EXE_decarabia"))
            .args(prefix)
            .arg(&invalid)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(output.stderr.starts_with(b"Usage: decarabia"));
    }
}

#[test]
fn invalid_invocations_report_input_error() {
    for args in [&[][..], &["unknown"], &["--help", "extra"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_decarabia"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

fn broken_pipe() -> std::io::PipeWriter {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    writer
}

#[test]
fn closed_stdout_reports_failure_without_panicking() {
    for flag in ["--help", "--version"] {
        let output = Command::new(env!("CARGO_BIN_EXE_decarabia"))
            .arg(flag)
            .stdout(broken_pipe())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn closed_stderr_preserves_the_input_error_status() {
    let output = Command::new(env!("CARGO_BIN_EXE_decarabia"))
        .arg("unknown")
        .stderr(broken_pipe())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}
