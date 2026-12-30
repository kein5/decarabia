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
       decarabia repair PACKAGE
       decarabia remove PACKAGE [--project OWNER]
       decarabia doctor
       decarabia gc [--dry-run]
       With feature hub:
       decarabia search NAME [--task T] [--language L] [--license ID] [--size RANGE]
       decarabia info REPO[@SHA] | github:OWNER/REPO@TAG
       decarabia install (REPO[@SHA] | github:OWNER/REPO@TAG) DIR ID VERSION RUNTIME RUNTIME_VERSION FORMAT [--file PATH=ROLE] [--terms ASSET] [--accept HASH] [--accept-unknown HASH]
       decarabia sync PROJECT BUNDLE LOCK --accept HASH [--accept-unknown HASH]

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
        #[cfg(feature = "hub")]
        ["info", reference] => {
            if reference.starts_with("github:") {
                decarabia::github::inspect(reference).map(|i| i.summary())
            } else {
                decarabia::hub::inspect(reference).map(|i| i.summary())
            }
        }
        #[cfg(feature = "hub")]
        ["install" | "sync", ..] => {
            return online(&args).map_err(|e| {
                let m = e.to_string();
                let code = if m.contains("CONSENT_REQUIRED")
                    || m.contains("UNKNOWN_TERMS")
                    || m.contains("approval")
                {
                    3
                } else if m.contains("INTEGRITY_MISMATCH") {
                    5
                } else {
                    4
                };
                (code, m)
            });
        }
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
        ["remove", id] => offline::remove(id, None),
        ["remove", id, "--project", owner] => offline::remove(id, Some(owner)),
        ["doctor"] => offline::doctor(),
        ["gc"] => offline::gc(false),
        ["gc", "--dry-run"] => offline::gc(true),
        ["list", filters @ ..] => offline::filtered(filters),
        ["tag", op @ ("add" | "remove"), package, value] => {
            offline::tag(package, value, *op == "add").map(|_| String::new())
        }
        ["path", id] => offline::path(id),
        ["repair", id] => return offline::repair(id),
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

#[cfg(feature = "hub")]
fn online(args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    use offline::online::{Approval, Selection, install, sync};
    let mut consent = Approval::default();
    let mut roles = std::collections::BTreeMap::new();
    let mut terms = None;
    let (prefix, opts) = args.split_at(
        args.iter()
            .position(|a| a.starts_with("--"))
            .unwrap_or(args.len()),
    );
    for pair in opts.chunks(2) {
        match pair {
            ["--accept", v] if consent.accept.is_none() => consent.accept = Some(v),
            ["--accept-unknown", v] if consent.unknown.is_none() => consent.unknown = Some(v),
            ["--terms", v] if args[0] == "install" && terms.is_none() => terms = Some(*v),
            ["--file", v] if args[0] == "install" => {
                let (path, role) = v.rsplit_once('=').ok_or("expected path=role")?;
                if roles.insert(path.into(), role.into()).is_some() {
                    return Err("duplicate file selection".into());
                }
            }
            _ => return Err("invalid install option".into()),
        }
    }
    let mut last = None;
    let mut progress = |p: offline::transfer::Progress<'_>| {
        let mark = (p.received / 1048576, p.total);
        if last != Some(mark) {
            let _ = writeln!(io::stderr(), "{} {}/{}", p.job, p.received, p.total);
            last = Some(mark);
        }
        true
    };
    match prefix {
        [
            "install",
            reference,
            dir,
            package,
            version,
            runtime,
            runtime_version,
            format,
        ] => install(
            dir.as_ref(),
            &Selection {
                reference,
                package,
                version,
                runtime,
                runtime_version,
                format,
                roles,
                terms,
            },
            consent,
            &mut progress,
        ),
        ["sync", project, bundle, lock] => sync(
            project.as_ref(),
            bundle.as_ref(),
            lock.as_ref(),
            consent,
            &mut progress,
        ),
        _ => Err(HELP.into()),
    }
}
