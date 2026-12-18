//! Bind approval to the exact reviewed selection, then resolve and register it.
use super::{
    transfer::{Download, Job, Observer},
    *,
};
use crate::{draft, hub, manifest::ArtifactRoles};
use std::collections::{BTreeMap, HashSet};
use toml::Value;
#[derive(Default)]
pub struct Approval<'a> {
    pub accept: Option<&'a str>,
    pub unknown: Option<&'a str>,
}
pub struct Selection<'a> {
    pub reference: &'a str,
    pub package: &'a str,
    pub version: &'a str,
    pub runtime: &'a str,
    pub runtime_version: &'a str,
    pub format: &'a str,
    pub roles: BTreeMap<String, String>,
}
fn write_once(path: &Path, data: &[u8]) -> Result<()> {
    if path.try_exists()? {
        if fs::read(path)? != data {
            return Err(format!("refusing to change {}", path.display()).into());
        }
        return Ok(());
    }
    let parent = path.parent().ok_or("missing bundle directory")?;
    let name = path.file_name().unwrap().to_string_lossy();
    let partial = parent.join(format!(".{name}.{}.part", std::process::id()));
    let mut out = fs::File::create_new(&partial)?;
    let result = (|| -> Result<()> {
        out.write_all(data)?;
        out.sync_all()?;
        drop(out);
        fs::hard_link(&partial, path)?;
        registry::sync_directory(parent)?;
        Ok(())
    })();
    let _ = fs::remove_file(partial);
    result
}
fn finish(job: &Job, mut plan: Plan) -> Result<String> {
    plan.job = Some(job.id.clone());
    job.materialize()?;
    let root = store::root()?;
    for f in &plan.files {
        if !store::blob_path(&root, &f.digest).try_exists()? {
            return Err("missing verified blob".into());
        }
    }
    let generation = registry::publish(&plan, &root.join("staging").join(&job.id))?;
    let _ = fs::remove_dir(root.join("staging").join(&job.id));
    Ok(format!(
        "{}lock {}\ninstalled {generation}",
        plan.summary,
        plan.hash()
    ))
}

pub fn install(
    dir: &Path,
    sel: &Selection,
    approval: Approval,
    progress: &mut Observer,
) -> Result<String> {
    use std::env::consts::{ARCH, OS};
    let Selection {
        reference,
        package,
        version,
        runtime,
        runtime_version,
        format,
        ref roles,
    } = *sel;
    package.parse::<PackageId>()?;
    version.parse::<PackageVersion>()?;
    runtime_version.parse::<PackageVersion>()?;
    if runtime.trim().is_empty() {
        return Err("missing runtime".into());
    }
    let inv = hub::inspect(reference)?;
    let selected = draft::select(&inv.files, roles)?;
    let paths = selected
        .iter()
        .map(|(f, role)| Ok((role.as_str(), f.path.parse::<RelativeFile>()?)))
        .collect::<Result<Vec<_>>>()?;
    ArtifactRoles::new(paths.iter().map(|(r, p)| (*r, p)))?;
    let (expression, url, body) = inv.terms()?;
    let unknown = expression == draft::UNKNOWN;
    let body_hash = Sha256Digest::from_bytes(body.as_bytes()).to_string();
    let mut manifest = toml::toml! {
    schema_version=1
    [package]
    id=(package)
    version=(version)
    [license]
    expression=(expression)
    url=(url)
    text_sha256=(body_hash.clone())
    requires_acceptance=true
    redistribution="unknown"
    [[variants]]
    id="selected"
    format=(format)
    [variants.requirements]
    os=[(OS)]
    arch=[(ARCH)]
    runtime=(runtime)
    runtime_version=(format!("={runtime_version}"))
    };
    let section = manifest["package"].as_table_mut().unwrap();
    for (field, values) in [
        ("tasks", inv.task.clone().into_iter().collect::<Vec<_>>()),
        ("languages", inv.languages.clone()),
        ("hub_tags", inv.tags.clone()),
    ] {
        section.insert(field.into(), Value::try_from(values)?);
    }
    let mut artifacts = vec![];
    let mut bytes = 0u64;
    for (file, role) in &selected {
        if role == "weights" && !file.path.ends_with(&format!(".{format}")) {
            return Err("weight format mismatch".into());
        }
        bytes = bytes.checked_add(file.size).ok_or("size overflow")?;
        let mut f = toml::toml! {
        role=(role.as_str())
        path=(file.path.clone())
        size=(i64::try_from(file.size)?)
        sha256_origin=(file.origin())
        [source]
        kind="huggingface"
        repo=(inv.repo.clone())
        revision=(inv.revision.clone())
        file=(file.path.clone())
        };
        if let Some(d) = &file.expected {
            f.insert("sha256".into(), Value::String(d.to_string()));
        }
        artifacts.push(Value::Table(f));
    }
    manifest["variants"].as_array_mut().unwrap()[0]
        .as_table_mut()
        .unwrap()
        .insert("artifacts".into(), Value::Array(artifacts));
    let draft_text = toml::to_string(&manifest)?;
    let review = Sha256Digest::from_bytes(format!("gated={}\n{draft_text}", inv.gated).as_bytes());
    let id = review.to_string();
    let needed = bytes
        .checked_mul(2)
        .and_then(|v| v.checked_add(crate::capacity::RESERVE))
        .ok_or("capacity overflow")?;
    if approval.accept.is_none() {
        return Ok(format!(
            "{}\n{draft_text}\n{}\nNo declared dependencies. Check completeness and terms.\n{bytes} bytes, reserve {needed}\n--accept {id}{}",
            inv.summary(),
            body.escape_debug(),
            if unknown {
                format!(" --accept-unknown {id}")
            } else {
                String::new()
            }
        ));
    }
    draft::approve(&id, unknown, approval.accept, approval.unknown)?;
    if inv.gated && std::env::var_os("HF_TOKEN").is_none() {
        return Err("Hub approval and HF_TOKEN required".into());
    }
    if dir.join("decarabia.lock").try_exists()? && !dir.join("catalog/hub.toml").try_exists()? {
        return Err("missing catalog for existing lock".into());
    }
    let mut job = Job::begin(&review, &[package.into()])?;
    let project = toml::toml! {schema_version=1
    [project]
    id=(package)
    [[requirements]]
    id=(package)
    version=(format!("={version}"))
    variant="selected"
    };
    fs::create_dir_all(dir)?;
    fs::create_dir_all(dir.join("terms"))?;
    fs::create_dir_all(dir.join("catalog"))?;
    let project_file = dir.join("decarabia.toml");
    write_once(&project_file, toml::to_string(&project)?.as_bytes())?;
    write_once(
        &dir.join("terms").join(format!("{body_hash}.txt")),
        body.as_bytes(),
    )?;
    write_once(&dir.join("review.toml"), draft_text.as_bytes())?;
    let catalog = dir.join("catalog/hub.toml");
    if fs::read_dir(dir.join("catalog"))?.any(|e| e.map_or(true, |f| f.path() != catalog)) {
        return Err("use a dedicated bundle directory".into());
    }
    let fixed = if catalog.try_exists()? {
        let text = fs::read_to_string(&catalog)?;
        let mut previous = text.parse::<Table>()?;
        crate::catalog::ManifestPins::default().pin(text.as_bytes())?;
        let mut pins = BTreeMap::new();
        let v = previous
            .get_mut("variants")
            .and_then(Value::as_array_mut)
            .and_then(|a| a.first_mut())
            .and_then(|v| v.get_mut("artifacts"))
            .and_then(Value::as_array_mut)
            .ok_or("invalid prior bundle")?;
        for item in v {
            if item.get("sha256_origin").and_then(Value::as_str) == Some("first-download") {
                let pin = item.as_table_mut().unwrap().remove("sha256").unwrap();
                pins.insert(
                    item["path"].as_str().unwrap().to_string(),
                    pin.as_str().unwrap().parse::<Sha256Digest>()?,
                );
            }
        }
        if previous != manifest {
            return Err("manifest differs from reviewed plan".into());
        }
        pins
    } else {
        BTreeMap::new()
    };
    job.record_review(unknown)?;
    job.queue(needed)?;
    let entries = manifest["variants"].as_array_mut().unwrap()[0]["artifacts"]
        .as_array_mut()
        .unwrap();
    for ((file, _), entry) in selected.iter().zip(entries) {
        let source = hub::inventory::url(&inv.repo, &inv.revision, &file.path)?;
        let spec = Download {
            url: &source,
            size: file.size.try_into()?,
            expected: file.expected.as_ref().or_else(|| fixed.get(&file.path)),
            gated: inv.gated,
        };
        let d = job.fetch(&spec, progress)?;
        entry
            .as_table_mut()
            .unwrap()
            .insert("sha256".into(), Value::String(file.pin(d)?.to_string()));
    }
    let raw = toml::to_string(&manifest)?;
    write_once(&catalog, raw.as_bytes())?;
    let plan = plan::build(&project_file, dir, runtime, runtime_version, format)?;
    if fs::read(&project_file)? != toml::to_string(&project)?.as_bytes() {
        return Err("project changed".into());
    }
    if plan.pins.len() != 1 || plan.pins[0].2 != Sha256Digest::from_bytes(raw.as_bytes()) {
        return Err("reviewed manifest changed".into());
    }
    write_once(&dir.join("decarabia.lock"), plan.lock.as_bytes())?;
    finish(&job, plan)
}

pub fn sync(
    project: &Path,
    bundle: &Path,
    lock: &Path,
    approval: Approval,
    progress: &mut Observer,
) -> Result<String> {
    let bytes = fs::read_to_string(lock)?;
    let table = bytes.parse::<Table>()?;
    let plan = plan::build(
        project,
        bundle,
        field(&table, "runtime")?,
        field(&table, "runtime_version")?,
        field(&table, "format")?,
    )?;
    if plan.lock != bytes {
        return Err("lock mismatch".into());
    }
    let unknown = plan
        .terms
        .iter()
        .any(|t| t.terms.expression == draft::UNKNOWN);
    draft::approve(&plan.hash(), unknown, approval.accept, approval.unknown)?;
    let mut job = Job::begin(
        &plan.hash().parse()?,
        &plan
            .pins
            .iter()
            .map(|(p, _, _)| p.to_string())
            .collect::<Vec<_>>(),
    )?;
    job.record_review(unknown)?;
    let mut verified = HashSet::new();
    let root = store::root()?;
    for f in &plan.files {
        let path = store::blob_path(&root, &f.digest);
        if path.try_exists()?
            && f.digest
                .verify_artifact(registry::open(&root, &path)?, f.size)?
        {
            verified.insert(f.digest.clone());
        }
    }
    job.queue(
        crate::capacity::estimate(plan.files.iter().map(|f| (&f.digest, f.size)), &verified)?
            .required,
    )?;
    let mut policies = BTreeMap::new();
    for node in table["packages"].as_array().unwrap() {
        for f in node["variant"]["artifacts"].as_array().unwrap() {
            let digest = f["sha256"].as_str().unwrap().parse()?;
            if verified.contains(&digest) {
                continue;
            }
            let source = &f["source"];
            let (url, gated) = if let Some(url) = source.get("url") {
                (url.as_str().unwrap().to_string(), false)
            } else {
                let repo = source["repo"].as_str().unwrap();
                let rev = source["revision"].as_str().unwrap();
                let reference = format!("{repo}@{rev}");
                if !policies.contains_key(&reference) {
                    policies.insert(reference.clone(), hub::inspect(&reference)?.gated);
                }
                (
                    hub::inventory::url(repo, rev, source["file"].as_str().unwrap())?,
                    policies[&reference],
                )
            };
            job.fetch(
                &Download {
                    url: &url,
                    size: (f["size"].as_integer().unwrap() as u64).try_into()?,
                    expected: Some(&digest),
                    gated,
                },
                progress,
            )?;
            verified.insert(digest);
        }
    }
    finish(&job, plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        process::Command,
        thread,
    };
    #[test]
    fn reviewed_transfer() {
        if std::env::var_os("DECA_MOCK_CHILD").is_none() {
            let root = std::env::temp_dir().join(format!("deca-review-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "offline::online::tests::reviewed_transfer"])
                .env("DECA_MOCK_CHILD", "1")
                .env("DECARABIA_HOME", root.join("store"))
                .env("HF_TOKEN", "hf_mock")
                .status()
                .unwrap();
            fs::remove_dir_all(root).unwrap();
            assert!(status.success());
            return;
        }
        let root = store::root().unwrap();
        let dir = root.parent().unwrap().join("bundle");
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        hub::http::MOCK.set(Some(server.local_addr().unwrap()));
        let worker = thread::spawn(move || {
            let mut requests = vec![];
            for step in 0..9 {
                let (mut c, _) = server.accept().unwrap();
                let mut req = String::new();
                for line in BufReader::new(&c).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    req += &line;
                }
                let body = if req.contains("example.org/logmel/") {
                    assert!(!req.contains("Authorization"));
                    if step == 6 {
                        "synthetic frontend weightx\n"
                    } else {
                        include_str!("../../tests/fixtures/demo/import/logmel/frontend.onnx")
                    }
                } else if req.contains("search=limited") {
                    write!(c,"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 90\r\nContent-Length: 0\r\n\r\n").unwrap();
                    requests.push(req);
                    continue;
                } else if req.contains("/api/models/") {
                    assert!(!req.contains("Authorization"));
                    r#"{"id":"test/tiny","private":false,"gated":"manual","sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","siblings":[{"rfilename":"tiny.onnx","size":4}],"pipeline_tag":"asr","tags":["ja"]}"#
                } else if req.contains("/resolve/") {
                    assert!(req.contains("Authorization: Bearer hf_mock"));
                    write!(c,"HTTP/1.1 302 Found\r\nLocation: https://us.aws.cdn.hf.co/tiny?sig=private_test\r\nContent-Length: 0\r\n\r\n").unwrap();
                    requests.push(req);
                    continue;
                } else {
                    assert!(req.contains("us.aws.cdn.hf.co") && !req.contains("Authorization"));
                    "data"
                };
                write!(
                    c,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
                requests.push(req);
            }
            requests
        });
        let sel = Selection {
            reference: "test/tiny",
            package: "demo/tiny",
            version: "1.0.0",
            runtime: "onnxruntime",
            runtime_version: "1.18.0",
            format: "onnx",
            roles: BTreeMap::new(),
        };
        let preview = install(&dir, &sel, Approval::default(), &mut |_| true).unwrap();
        assert!(preview.contains("first-download"));
        let key = preview
            .split("--accept ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        let accept = |unknown| Approval {
            accept: Some(key),
            unknown,
        };
        assert!(
            install(&dir, &sel, accept(None), &mut |_| true)
                .unwrap_err()
                .to_string()
                .contains("UNKNOWN_TERMS")
        );
        assert!(!dir.exists());
        assert_eq!(
            install(&dir, &sel, accept(Some(key)), &mut |_| false)
                .unwrap_err()
                .to_string(),
            "CANCELLED"
        );
        assert!(!dir.join("decarabia.lock").exists());
        install(&dir, &sel, accept(Some(key)), &mut |_| true).unwrap();

        let lock = fs::read_to_string(dir.join("decarabia.lock")).unwrap();
        assert!(
            lock.contains("first-download")
                && lock.contains(&Sha256Digest::from_bytes(b"data").to_string())
        );
        for b in [
            lock.into_bytes(),
            fs::read(store::database_path(&root)).unwrap(),
        ] {
            for secret in ["hf_mock", "private_test"] {
                assert!(!b.windows(secret.len()).any(|w| w == secret.as_bytes()))
            }
        }
        assert!(filtered(&["--language", "ja"]).unwrap().is_empty());
        assert!(
            filtered(&["--hub-tag", "ja"])
                .unwrap()
                .contains("demo/tiny")
        );
        verify("demo/tiny").unwrap();

        let bundle = root.parent().unwrap().join("catalog-sync");
        let project = bundle.join("project");
        let lock = bundle.join("lock");
        for file in ["catalog/logmel.toml", "terms/logmel.txt"] {
            let path = bundle.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::copy(Path::new("tests/fixtures/demo").join(file), path).unwrap();
        }
        fs::write(
            &project,
            r#"schema_version=1
[project]
id="test"
[[requirements]]
id="demo/logmel"
version="=1.0.3"
variant="onnx-cpu"
"#,
        )
        .unwrap();
        resolve(&project, &bundle, &lock, "onnxruntime", "1.18.0", "onnx").unwrap();
        let pin = Sha256Digest::from_bytes(&fs::read(&lock).unwrap()).to_string();
        let run = || {
            sync(
                &project,
                &bundle,
                &lock,
                Approval {
                    accept: Some(&pin),
                    unknown: None,
                },
                &mut |_| true,
            )
        };
        assert!(
            run()
                .unwrap_err()
                .to_string()
                .contains("INTEGRITY_MISMATCH")
        );
        assert!(path("demo/logmel").is_err());
        run().unwrap();
        verify("demo/logmel").unwrap();
        let err = hub::search(&hub::Query {
            search: "limited",
            ..Default::default()
        })
        .err()
        .unwrap()
        .to_string();
        assert!(err.contains("429") && err.contains("90"));
        assert_eq!(worker.join().unwrap().len(), 9);
    }
}
