use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

const HELP: &str = "Usage: deca --help | --version

Model management commands are not implemented yet.";

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let output = match (
        args.next().as_deref().and_then(|arg| arg.to_str()),
        args.next(),
    ) {
        (Some("--help"), None) => HELP,
        (Some("--version"), None) => concat!("deca ", env!("CARGO_PKG_VERSION")),
        _ => {
            let _ = writeln!(io::stderr(), "{HELP}");
            return ExitCode::from(2);
        }
    };

    if let Err(error) = writeln!(io::stdout(), "{output}") {
        if error.kind() != io::ErrorKind::BrokenPipe {
            let _ = writeln!(io::stderr(), "deca: failed to write to stdout: {error}");
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
