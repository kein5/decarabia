//! Bind approval to the exact reviewed selection, then resolve and register it.
use super::{
    transfer::{Download, Job, Observer},
    *,
};
use crate::{draft, github, hub, manifest::ArtifactRoles};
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
    pub terms: Option<&'a str>,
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
fn finish(job: &Job, plan: Plan) -> Result<String> {
    finish_at(&store::root()?, job, plan)
}
fn finish_at(root: &Path, job: &Job, mut plan: Plan) -> Result<String> {
    plan.job = Some(job.id.clone());
    job.materialize()?;
    for f in &plan.files {
        if !store::blob_path(root, &f.digest).try_exists()? {
            return Err("missing verified blob".into());
        }
    }
    let generation = registry::publish_at(
        root.to_path_buf(),
        &plan,
        &root.join("staging").join(&job.id),
    )?;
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
    if sel.reference.starts_with("github:") {
        let token = match std::env::var_os("GITHUB_TOKEN") {
            Some(v) => Some(v.into_string().map_err(|_| "invalid GITHUB_TOKEN")?),
            None => None,
        };
        return install_github_with(
            &store::root()?,
            dir,
            sel,
            approval,
            progress,
            token.as_deref(),
            hub::http::connection,
        );
    }
    if sel.terms.is_some() {
        return Err("--terms is only supported for GitHub Releases".into());
    }
    use std::env::consts::{ARCH, OS};
    let Selection {
        reference,
        package,
        version,
        runtime,
        runtime_version,
        format,
        ref roles,
        terms: _,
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
    let review =
        Sha256Digest::from_bytes(format!("{}{draft_text}", inv.review_policy()).as_bytes());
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
    if inv.requires_token() && std::env::var_os("HF_TOKEN").is_none() {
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
            requires_token: inv.requires_token(),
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

fn install_github_with(
    root: &Path,
    dir: &Path,
    sel: &Selection,
    approval: Approval,
    progress: &mut Observer,
    token: Option<&str>,
    connect: impl Fn(&str) -> Result<curl::easy::Easy>,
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
        terms,
    } = *sel;
    package.parse::<PackageId>()?;
    version.parse::<PackageVersion>()?;
    runtime_version.parse::<PackageVersion>()?;
    if runtime.trim().is_empty() {
        return Err("missing runtime".into());
    }
    let inv = github::inspect_with(reference, token, &connect)?;
    let candidates = inv.candidates();
    let selected = draft::select_explicit(&candidates, roles)?;
    let paths = selected
        .iter()
        .map(|(f, role)| Ok((role.as_str(), f.path.parse::<RelativeFile>()?)))
        .collect::<Result<Vec<_>>>()?;
    ArtifactRoles::new(paths.iter().map(|(r, p)| (*r, p)))?;
    let (expression, url, body, terms_note) = match inv.terms_asset(terms)? {
        Some(asset) => {
            let (terms_url, text) = github::fetch_terms_with(&inv.repo, &inv.tag, asset, &connect)?;
            (
                draft::RELEASE_TERMS.to_owned(),
                terms_url,
                text,
                "Terms text pinned verbatim from release asset; prose is not auto-interpreted.",
            )
        }
        None => (
            draft::UNKNOWN.to_owned(),
            inv.html_url.clone(),
            draft::DISCLOSURE.to_owned(),
            "No terms asset pinned; repository SPDX is not applied to release weights.",
        ),
    };
    let unknown = expression == draft::UNKNOWN;
    let body_hash = Sha256Digest::from_bytes(body.as_bytes()).to_string();
    let mut manifest = toml::toml! {
    schema_version=1
    [package]
    id=(package)
    version=(version)
    tasks=[]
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
        sha256_origin=(file.provenance().as_lock_str())
        [source]
        kind="github-release"
        repo=(inv.repo.clone())
        tag=(inv.tag.clone())
        asset=(file.path.clone())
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
    let review = Sha256Digest::from_bytes(format!("github-release\n{draft_text}").as_bytes());
    let id = review.to_string();
    let needed = bytes
        .checked_mul(2)
        .and_then(|v| v.checked_add(crate::capacity::RESERVE))
        .ok_or("capacity overflow")?;
    if approval.accept.is_none() {
        return Ok(format!(
            "{}\n{draft_text}\n{}\n{terms_note} No declared dependencies. Check completeness and terms.\n{bytes} bytes, reserve {needed}\n--accept {id}{}",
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
    if dir.join("decarabia.lock").try_exists()? {
        return Err("lock already fixed: use sync to verify and reuse the recorded hashes".into());
    }
    let mut job = Job::begin_at(root.to_path_buf(), &review, &[package.into()])?;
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
    let catalog = dir.join("catalog/github-release.toml");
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
        let source = github::asset_url(&inv.repo, &inv.tag, &file.path)?;
        let spec = Download {
            url: &source,
            size: file.size.try_into()?,
            expected: file.expected.as_ref().or_else(|| fixed.get(&file.path)),
            requires_token: false,
        };
        let d = job.fetch_with(&spec, progress, &connect)?;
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
    finish_at(root, &job, plan)
}

pub fn sync(
    project: &Path,
    bundle: &Path,
    lock: &Path,
    approval: Approval,
    progress: &mut Observer,
) -> Result<String> {
    sync_with(
        &store::root()?,
        project,
        bundle,
        lock,
        approval,
        progress,
        hub::http::connection,
    )
}

fn sync_with(
    root: &Path,
    project: &Path,
    bundle: &Path,
    lock: &Path,
    approval: Approval,
    progress: &mut Observer,
    connect: impl Fn(&str) -> Result<curl::easy::Easy>,
) -> Result<String> {
    let bytes = fs::read_to_string(lock)?;
    let table = parse_lock(&bytes)?;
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
    let mut job = Job::begin_at(
        root.to_path_buf(),
        &plan.hash().parse()?,
        &plan
            .pins
            .iter()
            .map(|(p, _, _)| p.to_string())
            .collect::<Vec<_>>(),
    )?;
    job.record_review(unknown)?;
    let mut verified = HashSet::new();
    for f in &plan.files {
        let path = store::blob_path(root, &f.digest);
        if path.try_exists()?
            && f.digest
                .verify_artifact(registry::open(root, &path)?, f.size)?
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
            let (url, requires_token) = match source["kind"].as_str().unwrap() {
                "https" => (source["url"].as_str().unwrap().to_string(), false),
                "github-release" => (
                    github::asset_url(
                        source["repo"].as_str().unwrap(),
                        source["tag"].as_str().unwrap(),
                        source["asset"].as_str().unwrap(),
                    )?,
                    false,
                ),
                "huggingface" => {
                    let repo = source["repo"].as_str().unwrap();
                    let rev = source["revision"].as_str().unwrap();
                    let reference = format!("{repo}@{rev}");
                    if !policies.contains_key(&reference) {
                        policies.insert(
                            reference.clone(),
                            hub::inspect(&reference)?.requires_token(),
                        );
                    }
                    (
                        hub::inventory::url(repo, rev, source["file"].as_str().unwrap())?,
                        policies[&reference],
                    )
                }
                other => return Err(format!("unsupported source kind {other:?}").into()),
            };
            job.fetch_with(
                &Download {
                    url: &url,
                    size: (f["size"].as_integer().unwrap() as u64).try_into()?,
                    expected: Some(&digest),
                    requires_token,
                },
                progress,
                &connect,
            )?;
            verified.insert(digest);
        }
    }
    finish_at(root, &job, plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::atomic::{AtomicUsize, Ordering},
        thread,
    };

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "decarabia-gh-online-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn http_reply(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {status}\r\n").into_bytes();
        for (k, v) in headers {
            out.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
        }
        out.extend_from_slice(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
        out.extend_from_slice(body);
        out
    }

    fn start_server(
        handler: impl Fn(&str, usize) -> Vec<u8> + Send + 'static,
        expected_requests: usize,
    ) -> (std::net::SocketAddr, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut requests = vec![];
            for idx in 0..expected_requests {
                let (mut conn, _) = listener.accept().unwrap();
                let mut req = String::new();
                for line in BufReader::new(&conn).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    req.push_str(&line);
                    req.push('\n');
                }
                let reply = handler(&req, idx);
                requests.push(req);
                conn.write_all(&reply).unwrap();
            }
            requests
        });
        (addr, handle)
    }

    fn connect_local(addr: std::net::SocketAddr) -> impl Fn(&str) -> Result<curl::easy::Easy> {
        move |url| {
            let path = url
                .strip_prefix("https://")
                .and_then(|s| s.split_once('/'))
                .map_or("/", |(_, p)| p);
            let mut e = curl::easy::Easy::new();
            e.proxy("")?;
            e.url(&format!("http://{addr}/{path}"))?;
            Ok(e)
        }
    }

    fn extract_accept_hash(preview: &str) -> String {
        preview
            .lines()
            .find_map(|l| l.strip_prefix("--accept "))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    }

    fn run_child(test: &str, token: Option<&str>) {
        let name = test.rsplit("::").next().unwrap();
        let work = TempDir::new(&format!("{name}-{}", token.is_some()));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", test])
            .env("DECA_PRIVATE_TEST", test)
            .env("DECARABIA_HOME", work.0.join("store"));
        match token {
            Some(t) => child.env("HF_TOKEN", t),
            None => child.env_remove("HF_TOKEN"),
        };
        assert!(child.status().unwrap().success(), "{test} failed in child");
    }

    const PRIVATE_REV: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn model_json(id: &str, private: &str) -> String {
        format!(
            r#"{{"id":"{id}","private":{private},"gated":false,"sha":"{PRIVATE_REV}","siblings":[{{"rfilename":"LICENSE","size":20}},{{"rfilename":"secret.onnx","size":4}}],"pipeline_tag":"asr","tags":[],"cardData":{{"license":"mit"}}}}"#
        )
    }

    fn request_line(req: &str) -> (&str, bool) {
        let auth = req.contains("Authorization");
        if auth {
            assert!(req.contains("Authorization: Bearer hf_mock\n"));
        }
        (req.split_whitespace().nth(1).unwrap(), auth)
    }

    #[test]
    fn private_metadata_retries_with_token_only_for_direct_model_queries() {
        const TEST: &str = "offline::online::tests::private_metadata_retries_with_token_only_for_direct_model_queries";
        if std::env::var("DECA_PRIVATE_TEST").as_deref() != Ok(TEST) {
            run_child(TEST, Some("hf_mock"));
            run_child(TEST, None);
            run_child(TEST, Some("hf_"));
            return;
        }
        let token = std::env::var("HF_TOKEN").ok();
        assert!(matches!(token.as_deref(), None | Some("hf_mock" | "hf_")));
        let (addr, server) = start_server(
            |req, _| {
                let (path, auth) = request_line(req);
                if path.starts_with("/huggingface.co/api/models?") {
                    assert!(!auth, "search sent credentials");
                    return http_reply("404 Not Found", &[], b"");
                }
                let repo = path
                    .strip_prefix("/huggingface.co/api/models/")
                    .and_then(|p| p.strip_suffix("?blobs=true"))
                    .unwrap_or_else(|| panic!("unexpected request"));
                let json = |private| model_json(repo, private);
                match (repo, auth) {
                    ("test/public", false) => http_reply("200 OK", &[], json("false").as_bytes()),
                    ("test/leak", false) => http_reply("200 OK", &[], json("true").as_bytes()),
                    ("test/moved", false) => http_reply("401 Unauthorized", &[], b""),
                    ("test/flip", false) => http_reply("403 Forbidden", &[], b""),
                    (_, false) => http_reply("404 Not Found", &[], b""),
                    ("test/moved", true) => http_reply(
                        "302 Found",
                        &[(
                            "Location",
                            "https://huggingface.co/api/models/test/public?blobs=true",
                        )],
                        b"",
                    ),
                    ("test/busy", true) => {
                        http_reply("429 Too Many Requests", &[("Retry-After", "hf_mock")], b"")
                    }
                    ("test/flip", true) => http_reply("200 OK", &[], json("false").as_bytes()),
                    ("test/vague", true) => http_reply("200 OK", &[], json("null").as_bytes()),
                    ("test/secret", true) => http_reply("200 OK", &[], json("true").as_bytes()),
                    _ => panic!("unexpected request"),
                }
            },
            if token.as_deref() == Some("hf_mock") {
                13
            } else {
                1
            },
        );
        hub::http::MOCK.set(Some(addr));
        let denied = |reference: &str| hub::inspect(reference).err().unwrap().to_string();
        let unavailable = "Hub repository unavailable or requires approval";
        if token.as_deref() != Some("hf_mock") {
            let expected = if token.is_some() {
                "invalid HF_TOKEN"
            } else {
                unavailable
            };
            assert_eq!(denied("test/secret"), expected);
            assert_eq!(server.join().unwrap().len(), 1);
            return;
        }
        let public = hub::inspect("test/public").unwrap();
        assert!(!public.private && !public.requires_token());
        let search = hub::search(&hub::Query {
            search: "secret",
            ..Default::default()
        });
        assert_eq!(search.err().unwrap().to_string(), unavailable);
        assert_eq!(denied("test/moved"), "Hub HTTP 302");
        assert_eq!(denied("test/busy"), "RATE_LIMITED 429");
        for reference in ["test/flip", "test/leak", "test/vague"] {
            assert!(denied(reference).contains("visibility"), "{reference}");
        }
        let secret = hub::inspect("test/secret").unwrap();
        assert!(secret.private && !secret.gated && secret.requires_token());
        assert!(secret.summary().contains(" gated=false private=true "));
        assert_eq!(secret.terms().unwrap().0, draft::UNKNOWN);
        let requests = server.join().unwrap();
        let authorized = requests
            .iter()
            .map(|r| request_line(r))
            .filter(|(_, auth)| *auth)
            .map(|(path, _)| path)
            .collect::<Vec<_>>();
        assert_eq!(
            authorized,
            ["moved", "busy", "flip", "vague", "secret"]
                .map(|name| format!("/huggingface.co/api/models/test/{name}?blobs=true"))
        );
        assert_eq!(requests.len(), 13);
    }

    #[test]
    fn private_install_and_sync_send_token_only_to_hub_after_approval() {
        const TEST: &str = "offline::online::tests::private_install_and_sync_send_token_only_to_hub_after_approval";
        if std::env::var("DECA_PRIVATE_TEST").as_deref() != Ok(TEST) {
            run_child(TEST, Some("hf_mock"));
            return;
        }
        assert!(std::env::var("HF_TOKEN").as_deref() == Ok("hf_mock"));
        let root = store::root().unwrap();
        let dir = root.parent().unwrap().join("bundle");
        let fresh = root.parent().unwrap().join("fresh-store");
        let meta = "/huggingface.co/api/models/test/secret?blobs=true";
        let pinned =
            format!("/huggingface.co/api/models/test/secret/revision/{PRIVATE_REV}?blobs=true");
        let revision = pinned.clone();
        let resolve = format!("/huggingface.co/test/secret/resolve/{PRIVATE_REV}/secret.onnx");
        let cdn = "/us.aws.cdn.hf.co/secret?sig=private_test";
        let served = resolve.clone();
        let (addr, server) = start_server(
            move |req, _| match request_line(req) {
                (p, false) if p == meta || p == revision => http_reply("404 Not Found", &[], b""),
                (p, true) if p == meta || p == revision => {
                    http_reply("200 OK", &[], model_json("test/secret", "true").as_bytes())
                }
                (p, true) if p == served => http_reply(
                    "302 Found",
                    &[(
                        "Location",
                        "https://us.aws.cdn.hf.co/secret?sig=private_test",
                    )],
                    b"",
                ),
                (p, false) if p == cdn => http_reply("200 OK", &[], b"data"),
                _ => panic!("unexpected request"),
            },
            12,
        );
        hub::http::MOCK.set(Some(addr));
        let sel = Selection {
            reference: "test/secret",
            package: "demo/secret",
            version: "1.0.0",
            runtime: "onnxruntime",
            runtime_version: "1.18.0",
            format: "onnx",
            roles: BTreeMap::new(),
            terms: None,
        };
        let preview = install(&dir, &sel, Approval::default(), &mut |_| true).unwrap();
        assert!(preview.contains(" gated=false private=true "), "{preview}");
        assert!(preview.contains(draft::UNKNOWN), "{preview}");
        let id = extract_accept_hash(&preview);
        assert!(
            preview.contains(&format!("--accept-unknown {id}")),
            "{preview}"
        );
        let err = install(
            &dir,
            &sel,
            Approval {
                accept: Some(&id),
                unknown: None,
            },
            &mut |_| true,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("UNKNOWN_TERMS"), "{err}");
        assert!(!dir.exists() && !root.exists());
        let approved = Approval {
            accept: Some(&id),
            unknown: Some(&id),
        };
        install(&dir, &sel, approved, &mut |_| true).unwrap();
        let lock = fs::read_to_string(dir.join("decarabia.lock")).unwrap();
        assert!(
            lock.contains(&Sha256Digest::from_bytes(b"data").to_string()),
            "{lock}"
        );
        let pin = Sha256Digest::from_bytes(lock.as_bytes()).to_string();
        sync_with(
            &fresh,
            &dir.join("decarabia.toml"),
            &dir,
            &dir.join("decarabia.lock"),
            Approval {
                accept: Some(&pin),
                unknown: Some(&pin),
            },
            &mut |_| true,
            hub::http::connection,
        )
        .unwrap();
        let requests = server.join().unwrap();
        let seen = requests.iter().map(|r| request_line(r)).collect::<Vec<_>>();
        let review = [(meta, false), (meta, true)];
        let pinned_review = [(pinned.as_str(), false), (pinned.as_str(), true)];
        let fetch = [(resolve.as_str(), true), (cdn, false)];
        assert_eq!(
            seen,
            [review, review, review, fetch, pinned_review, fetch].concat()
        );
        for bytes in [
            lock.into_bytes(),
            fs::read(store::database_path(&root)).unwrap(),
            fs::read(store::database_path(&fresh)).unwrap(),
        ] {
            for secret in ["hf_mock", "private_test"] {
                assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
            }
        }
    }

    #[test]
    fn sync_checks_lock_version_before_reading_project() {
        let work = TempDir::new("lock-version");
        let lock = work.0.join("decarabia.lock");
        fs::write(
            &lock,
            "schema_version = 2\nruntime = 'ort'\nruntime_version = '1.0.0'\nformat = 'onnx'",
        )
        .unwrap();
        let missing = work.0.join("missing");
        let err = sync_with(
            &missing,
            &missing,
            &missing,
            &lock,
            Approval::default(),
            &mut |_| true,
            |_| panic!("unexpected connection"),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "expected lock schema_version = 1");
        assert!(!missing.exists());
    }

    #[test]
    fn github_preview_creates_no_files_and_omitted_selection_stops() {
        let work = TempDir::new("preview");
        let store = work.0.join("store");
        let bundle = work.0.join("bundle");
        let weights = b"onnx-weights";
        let digest = Sha256Digest::from_bytes(weights);
        let release_json = format!(
            r#"{{
                "tag_name": "v1.0.0",
                "draft": false,
                "prerelease": false,
                "html_url": "https://github.com/demo/asr/releases/tag/v1.0.0",
                "assets": [
                    {{"id": 1, "name": "model.onnx", "size": {}, "digest": "sha256:{digest}"}},
                    {{"id": 2, "name": "config.json", "size": 2, "digest": null}}
                ]
            }}"#,
            weights.len()
        );
        let (addr, server) = start_server(
            move |_, _| {
                http_reply(
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    release_json.as_bytes(),
                )
            },
            2,
        );

        // 1. Omitting --file selection stops immediately without creating any files.
        let sel_empty = Selection {
            reference: "github:demo/asr@v1.0.0",
            package: "demo/asr",
            version: "1.0.0",
            runtime: "onnxruntime",
            runtime_version: "1.18.0",
            format: "onnx",
            roles: BTreeMap::new(),
            terms: None,
        };
        let err = install_github_with(
            &store,
            &bundle,
            &sel_empty,
            Approval::default(),
            &mut |_| true,
            None,
            connect_local(addr),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("explicit file selection required"), "{err}");
        assert!(!bundle.exists());
        assert!(!store.exists());

        // 2. Preview with explicit selection prints provenance & unknown-terms prompt without creating files.
        let sel = Selection {
            roles: BTreeMap::from([
                ("model.onnx".into(), "weights".into()),
                ("config.json".into(), "support".into()),
            ]),
            ..sel_empty
        };
        let preview = install_github_with(
            &store,
            &bundle,
            &sel,
            Approval::default(),
            &mut |_| true,
            None,
            connect_local(addr),
        )
        .unwrap();
        assert!(preview.contains("source-api"), "{preview}");
        assert!(preview.contains("first-download"), "{preview}");
        assert!(preview.contains("computed-on-download"), "{preview}");
        assert!(preview.contains("--accept-unknown"), "{preview}");
        assert!(!bundle.exists(), "preview must not create bundle directory");
        assert!(!store.exists(), "preview must not create store directory");
        server.join().unwrap();
    }

    #[test]
    fn github_unknown_terms_stop_then_install_and_sync_with_digest_and_null() {
        let work = TempDir::new("unknown-install");
        let store1 = work.0.join("store1");
        let store2 = work.0.join("store2");
        let bundle = work.0.join("bundle");
        let weights = b"onnx-weights-data";
        let config = b"{}";
        let w_digest = Sha256Digest::from_bytes(weights);
        let c_digest = Sha256Digest::from_bytes(config);
        let release_json = format!(
            r#"{{
                "tag_name": "v1.0.0",
                "draft": false,
                "prerelease": false,
                "html_url": "https://github.com/demo/asr/releases/tag/v1.0.0",
                "assets": [
                    {{"id": 1, "name": "model.onnx", "size": {}, "digest": "sha256:{w_digest}"}},
                    {{"id": 2, "name": "config.json", "size": {}, "digest": null}}
                ]
            }}"#,
            weights.len(),
            config.len()
        );
        let (addr, server) = start_server(
            move |req, _| {
                if req.starts_with("GET /repos/demo/asr/releases/tags/v1.0.0 ") {
                    http_reply(
                        "200 OK",
                        &[("Content-Type", "application/json")],
                        release_json.as_bytes(),
                    )
                } else if req.starts_with("GET /demo/asr/releases/download/v1.0.0/model.onnx ") {
                    http_reply(
                        "302 Found",
                        &[(
                            "Location",
                            "https://release-assets.githubusercontent.com/dl/model.onnx?sig=SECRET1",
                        )],
                        b"",
                    )
                } else if req.starts_with("GET /dl/model.onnx?sig=SECRET1 ") {
                    http_reply("200 OK", &[("ETag", "\"w1\"")], weights)
                } else if req.starts_with("GET /demo/asr/releases/download/v1.0.0/config.json ") {
                    http_reply(
                        "302 Found",
                        &[(
                            "Location",
                            "https://objects.githubusercontent.com/dl/config.json?sig=SECRET2",
                        )],
                        b"",
                    )
                } else if req.starts_with("GET /dl/config.json?sig=SECRET2 ") {
                    http_reply("200 OK", &[("ETag", "\"c1\"")], config)
                } else {
                    panic!("unexpected request: {req}");
                }
            },
            // 1 preview + 1 rejected-unknown + 1 install (api + 2 redirects + 2 bodies) + 1 sync (2 redirects + 2 bodies)
            11,
        );

        let sel = Selection {
            reference: "github:demo/asr@v1.0.0",
            package: "demo/asr",
            version: "1.0.0",
            runtime: "onnxruntime",
            runtime_version: "1.18.0",
            format: "onnx",
            roles: BTreeMap::from([
                ("model.onnx".into(), "weights".into()),
                ("config.json".into(), "support".into()),
            ]),
            terms: None,
        };

        let preview = install_github_with(
            &store1,
            &bundle,
            &sel,
            Approval::default(),
            &mut |_| true,
            Some("ghp_tok_do_not_store"),
            connect_local(addr),
        )
        .unwrap();
        let review_id = extract_accept_hash(&preview);

        // Passing only --accept stops on UNKNOWN_TERMS without touching disk.
        let err = install_github_with(
            &store1,
            &bundle,
            &sel,
            Approval {
                accept: Some(&review_id),
                unknown: None,
            },
            &mut |_| true,
            Some("ghp_tok_do_not_store"),
            connect_local(addr),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("UNKNOWN_TERMS"), "{err}");
        assert!(!bundle.exists());

        // Passing both --accept and --accept-unknown installs, pins null-digest asset, and records audit row.
        let out = install_github_with(
            &store1,
            &bundle,
            &sel,
            Approval {
                accept: Some(&review_id),
                unknown: Some(&review_id),
            },
            &mut |_| true,
            Some("ghp_tok_do_not_store"),
            connect_local(addr),
        )
        .unwrap();
        assert!(out.contains("installed "), "{out}");
        assert!(out.contains("source-api"), "{out}");
        assert!(
            out.contains("first-download; computed-on-download"),
            "{out}"
        );
        assert!(!out.contains("ghp_tok_do_not_store"));
        assert!(!out.contains("SECRET1"));
        assert!(!out.contains("SECRET2"));

        let lock_text = fs::read_to_string(bundle.join("decarabia.lock")).unwrap();
        assert!(
            lock_text.contains("kind = \"github-release\""),
            "{lock_text}"
        );
        assert!(
            lock_text.contains("sha256_origin = \"source-api\""),
            "{lock_text}"
        );
        assert!(
            lock_text.contains("sha256_origin = \"first-download\""),
            "{lock_text}"
        );
        assert!(lock_text.contains(&w_digest.to_string()), "{lock_text}");
        assert!(lock_text.contains(&c_digest.to_string()), "{lock_text}");
        assert!(!lock_text.contains("ghp_tok_do_not_store"));
        assert!(!lock_text.contains("SECRET1"));

        let db = rusqlite::Connection::open(store1.join("db.sqlite3")).unwrap();
        let audit_count: i64 = db
            .query_row("SELECT count(*) FROM unknown_approvals", [], |r| r.get(0))
            .unwrap();
        assert_eq!(audit_count, 1);
        let reviews: i64 = db
            .query_row(
                "SELECT count(*) FROM reviews WHERE unknown_terms = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(reviews, 1);

        // Sync reproduces the exact locked generation into a fresh second store (zero GitHub API calls).
        let lock_hash = Sha256Digest::from_bytes(lock_text.as_bytes()).to_string();
        let synced = sync_with(
            &store2,
            &bundle.join("decarabia.toml"),
            &bundle,
            &bundle.join("decarabia.lock"),
            Approval {
                accept: Some(&lock_hash),
                unknown: Some(&lock_hash),
            },
            &mut |_| true,
            connect_local(addr),
        )
        .unwrap();
        assert!(synced.contains("installed "), "{synced}");
        let reqs = server.join().unwrap();
        // Verify token was ONLY sent to /repos/... API requests and NEVER to download or CDN requests.
        for r in &reqs {
            if r.starts_with("GET /repos/") {
                assert!(r.contains("Authorization: Bearer ghp_tok_do_not_store"));
            } else {
                assert!(!r.contains("Authorization:"), "leaked auth to: {r}");
            }
        }
    }

    #[test]
    fn github_terms_file_change_invalidates_prior_approval() {
        let work = TempDir::new("terms-change");
        let store = work.0.join("store");
        let bundle = work.0.join("bundle");
        let weights = b"onnx-weights";
        let w_digest = Sha256Digest::from_bytes(weights);
        let terms_v1 = b"Voice model terms v1: credit required.\n";
        let terms_v2 = b"Voice model terms v2: non-commercial only.\n";
        let t1_digest = Sha256Digest::from_bytes(terms_v1);
        let t2_digest = Sha256Digest::from_bytes(terms_v2);
        let rel_v1 = format!(
            r#"{{
                "tag_name": "v1.0.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {{"id": 1, "name": "model.onnx", "size": {}, "digest": "sha256:{w_digest}"}},
                    {{"id": 2, "name": "TERMS.txt", "size": {}, "digest": "sha256:{t1_digest}"}}
                ]
            }}"#,
            weights.len(),
            terms_v1.len()
        );
        let rel_v2 = format!(
            r#"{{
                "tag_name": "v1.0.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {{"id": 1, "name": "model.onnx", "size": {}, "digest": "sha256:{w_digest}"}},
                    {{"id": 2, "name": "TERMS.txt", "size": {}, "digest": "sha256:{t2_digest}"}}
                ]
            }}"#,
            weights.len(),
            terms_v2.len()
        );

        let (addr, server) = start_server(
            move |req, idx| {
                if req.starts_with("GET /repos/") {
                    let body = if idx < 2 { &rel_v1 } else { &rel_v2 };
                    http_reply(
                        "200 OK",
                        &[("Content-Type", "application/json")],
                        body.as_bytes(),
                    )
                } else if req.starts_with("GET /demo/asr/releases/download/v1.0.0/TERMS.txt ") {
                    let body = if idx < 2 {
                        terms_v1.as_slice()
                    } else {
                        terms_v2.as_slice()
                    };
                    http_reply("200 OK", &[], body)
                } else {
                    panic!("unexpected request {idx}: {req}");
                }
            },
            4,
        );

        let sel = Selection {
            reference: "github:demo/asr@v1.0.0",
            package: "demo/asr",
            version: "1.0.0",
            runtime: "onnxruntime",
            runtime_version: "1.18.0",
            format: "onnx",
            roles: BTreeMap::from([("model.onnx".into(), "weights".into())]),
            terms: None,
        };

        let preview = install_github_with(
            &store,
            &bundle,
            &sel,
            Approval::default(),
            &mut |_| true,
            None,
            connect_local(addr),
        )
        .unwrap();
        assert!(
            preview.contains("LicenseRef-GitHub-Release-Terms"),
            "{preview}"
        );
        assert!(preview.contains("Voice model terms v1"), "{preview}");
        assert!(!preview.contains("--accept-unknown"), "{preview}");
        let old_id = extract_accept_hash(&preview);

        // Now TERMS.txt changed on the server: old approval hash must fail!
        let err = install_github_with(
            &store,
            &bundle,
            &sel,
            Approval {
                accept: Some(&old_id),
                unknown: None,
            },
            &mut |_| true,
            None,
            connect_local(addr),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("CONSENT_REQUIRED"), "{err}");
        assert!(!bundle.exists());
        assert!(!store.exists());
        server.join().unwrap();
    }
}

#[cfg(test)]
mod hub_tests {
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
                .args(["--exact", "offline::online::hub_tests::reviewed_transfer"])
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
            terms: None,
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
