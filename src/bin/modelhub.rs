use std::{env, process::ExitCode};

const HELP: &str = "Usage: modelhub --help | --version

Model management commands are not implemented yet.";

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    match (
        args.next().as_deref().and_then(|arg| arg.to_str()),
        args.next(),
    ) {
        (Some("--help"), None) => println!("{HELP}"),
        (Some("--version"), None) => println!("modelhub {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("{HELP}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
