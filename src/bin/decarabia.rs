use decarabia::offline;
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

const HELP: &str = "Usage: decarabia --help | --version
       decarabia resolve PROJECT BUNDLE LOCK RUNTIME VERSION FORMAT
       decarabia import PROJECT BUNDLE LOCK SOURCE [--accept LOCK_SHA256 [--accept-unknown LOCK_SHA256]]
       decarabia list [--task T] [--language L] [--tag TAG] [--hub-tag TAG]
       decarabia tag add|remove PACKAGE TAG
       decarabia path PACKAGE
       decarabia verify PACKAGE

BUNDLE contains catalog/*.toml and terms/*.txt. SOURCE contains a directory
per manifest stem. Review the terms before accepting the printed lock digest.
Use DECARABIA_HOME to select an absolute, private local store.";

fn failure(error: Box<dyn std::error::Error>, fallback: u8) -> (u8, String) {
    let code = if error.is::<offline::DatabaseError>() {
        4
    } else {
        fallback
    };
    (code, error.to_string())
}

fn run() -> Result<String, (u8, String)> {
    let usage = || (2, HELP.into());
    let args = env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().map_err(|_| usage()))
        .collect::<Result<Vec<_>, _>>()?;
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        #[cfg(feature = "hub")]
        ["search", name, args @ ..] => decarabia::hub::search_cli(name, args),
        ["--help"] => Ok(HELP.into()),
        ["--version"] => Ok(concat!("decarabia ", env!("CARGO_PKG_VERSION")).into()),
        ["resolve", project, bundle, lock, runtime, version, format] => offline::resolve(
            project.as_ref(),
            bundle.as_ref(),
            lock.as_ref(),
            runtime,
            version,
            format,
        ),
        ["import", project, bundle, lock, source, rest @ ..] => {
            let (accept, unknown) = match rest {
                [] => (None, None),
                ["--accept", digest] => (Some(*digest), None),
                ["--accept", digest, "--accept-unknown", other] => (Some(*digest), Some(*other)),
                _ => return Err(usage()),
            };
            return offline::import_approved(
                project.as_ref(),
                bundle.as_ref(),
                lock.as_ref(),
                source.as_ref(),
                accept,
                unknown,
            );
        }
        ["list", filters @ ..] => offline::filtered(filters),
        ["tag", op @ ("add" | "remove"), package, value] => {
            offline::tag(package, value, *op == "add").map(|_| String::new())
        }
        ["path", id] => offline::path(id),
        ["verify", id] => return offline::verify(id).map_err(|e| failure(e, 5)),
        _ => return Err(usage()),
    }
    .map_err(|e| failure(e, 2))
}

fn main() -> ExitCode {
    let output = match run() {
        Ok(output) => output,
        Err((code, message)) => {
            let _ = writeln!(io::stderr(), "{message}");
            return ExitCode::from(code);
        }
    };
    if !output.is_empty()
        && let Err(error) = writeln!(io::stdout(), "{output}")
    {
        if error.kind() != io::ErrorKind::BrokenPipe {
            let _ = writeln!(
                io::stderr(),
                "decarabia: failed to write to stdout: {error}"
            );
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
