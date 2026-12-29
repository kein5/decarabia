//! Synchronous GitHub Releases adapter using the official REST API only.
//!
//! GitHub has no cross-repository Release asset search; callers must specify
//! both repository and tag (`github:owner/repo@tag`). Repository-level SPDX
//! licenses are never treated as model weight licenses.

use crate::{
    catalog::{is_github_repo, is_github_tag},
    draft::{Candidate, HashProvenance},
    hub::{encode, http},
    integrity::Sha256Digest,
    manifest::RelativeFile,
    offline::transfer,
};
use curl::easy::{Easy, List};
use jzon::JsonValue as Value;
use std::{cell::RefCell, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;
const MAX_TERMS_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseRef {
    pub repo: String,
    pub tag: String,
}

impl ReleaseRef {
    pub fn parse(reference: &str) -> Result<Self> {
        let rest = reference
            .strip_prefix("github:")
            .ok_or("expected github:owner/repo@tag")?;
        let (repo, tag) = rest
            .split_once('@')
            .ok_or("expected github:owner/repo@tag (release tags must be specified explicitly)")?;
        if !is_github_repo(repo) {
            return Err("invalid GitHub repository (expected owner/repo)".into());
        }
        if !is_github_tag(tag) {
            return Err("invalid GitHub release tag".into());
        }
        Ok(Self {
            repo: repo.into(),
            tag: tag.into(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseAsset {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub digest: Option<Sha256Digest>,
}

impl ReleaseAsset {
    pub fn provenance(&self) -> HashProvenance {
        if self.digest.is_some() {
            HashProvenance::SourceApi
        } else {
            HashProvenance::ComputedOnDownload
        }
    }

    pub fn candidate(&self) -> Candidate {
        Candidate {
            path: self.name.clone(),
            size: self.size,
            expected: self.digest.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ReleaseInventory {
    pub repo: String,
    pub tag: String,
    pub html_url: String,
    pub prerelease: bool,
    pub assets: Vec<ReleaseAsset>,
}

impl ReleaseInventory {
    pub fn candidates(&self) -> Vec<Candidate> {
        self.assets.iter().map(ReleaseAsset::candidate).collect()
    }

    pub fn summary(&self) -> String {
        use std::fmt::Write;
        let mut s = format!(
            "github:{}@{} prerelease={} license=unverified (repository SPDX is not applied to release weights)\n",
            self.repo, self.tag, self.prerelease
        );
        for asset in &self.assets {
            let candidate = asset.candidate();
            let digest = asset
                .digest
                .as_ref()
                .map_or_else(|| "none".into(), ToString::to_string);
            writeln!(
                s,
                "{:?} {} {:?} {} digest={digest}",
                candidate.kind(),
                asset.size,
                asset.name,
                asset.provenance().display_label()
            )
            .unwrap();
        }
        let candidates = self.candidates();
        if let Some(reason) = crate::draft::unsupported_weights_reason(&candidates) {
            writeln!(s, "note: {reason}").unwrap();
        }
        s
    }

    pub fn terms_asset(&self, explicit: Option<&str>) -> Result<Option<&ReleaseAsset>> {
        let asset = match explicit {
            Some(name) => Some(
                self.assets
                    .iter()
                    .find(|a| a.name == name)
                    .ok_or("unknown terms asset")?,
            ),
            None => {
                let matches: Vec<_> = self
                    .assets
                    .iter()
                    .filter(|a| {
                        matches!(
                            a.name.to_ascii_lowercase().as_str(),
                            "terms.txt" | "terms.md" | "terms"
                        )
                    })
                    .collect();
                match matches.as_slice() {
                    [] => None,
                    [only] => Some(*only),
                    _ => return Err("multiple terms assets found: pass --terms ASSET".into()),
                }
            }
        };
        if let Some(a) = asset
            && !(1..=MAX_TERMS_BYTES as u64).contains(&a.size)
        {
            return Err("terms asset must be between 1 byte and 1 MiB".into());
        }
        Ok(asset)
    }
}

pub fn asset_url(repo: &str, tag: &str, asset: &str) -> Result<String> {
    if !is_github_repo(repo) {
        return Err("invalid GitHub repository".into());
    }
    if !is_github_tag(tag) {
        return Err("invalid GitHub release tag".into());
    }
    if asset.contains('/') {
        return Err("invalid GitHub release asset name".into());
    }
    asset.parse::<RelativeFile>()?;
    Ok(format!(
        "https://github.com/{repo}/releases/download/{}/{}",
        encode(tag),
        encode(asset)
    ))
}

fn env_token() -> Result<Option<String>> {
    let Some(token) = std::env::var_os("GITHUB_TOKEN") else {
        return Ok(None);
    };
    let token = token.into_string().map_err(|_| "invalid GITHUB_TOKEN")?;
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("invalid GITHUB_TOKEN".into());
    }
    Ok(Some(token))
}

pub fn inspect(reference: &str) -> Result<ReleaseInventory> {
    let token = env_token()?;
    inspect_with(reference, token.as_deref(), http::connection)
}

pub(crate) fn inspect_with(
    reference: &str,
    token: Option<&str>,
    connect: impl Fn(&str) -> Result<Easy>,
) -> Result<ReleaseInventory> {
    let target = ReleaseRef::parse(reference)?;
    let url = format!(
        "https://api.github.com/repos/{}/releases/tags/{}",
        target.repo,
        encode(&target.tag)
    );
    if http::host(&url)? != "api.github.com" {
        return Err("unexpected API origin".into());
    }
    let mut e = connect(&url)?;
    e.timeout(Duration::from_secs(45))?;
    let mut req_headers = List::new();
    req_headers.append("Accept: application/vnd.github+json")?;
    req_headers.append("X-GitHub-Api-Version: 2022-11-28")?;
    if let Some(tok) = token {
        if tok.is_empty() || !tok.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid GITHUB_TOKEN".into());
        }
        req_headers.append(&format!("Authorization: Bearer {tok}"))?;
    }
    e.http_headers(req_headers)?;

    let mut body = vec![];
    let mut limits = vec![];
    let mut remaining_zero = false;
    let mut has_retry_after = false;
    {
        let mut t = e.transfer();
        t.header_function(|line| {
            for key in [
                "X-RateLimit-Remaining",
                "X-RateLimit-Reset",
                "Retry-After",
                "RateLimit",
            ] {
                if let Some(v) = http::header(line, key) {
                    if key == "X-RateLimit-Remaining" && v == "0" {
                        remaining_zero = true;
                    }
                    if key == "Retry-After" {
                        has_retry_after = true;
                    }
                    limits.push(format!("{key} {v:?}"));
                }
            }
            true
        })?;
        t.write_function(|chunk| {
            if body.len() + chunk.len() > MAX_METADATA_BYTES {
                return Ok(0);
            }
            body.extend_from_slice(chunk);
            Ok(chunk.len())
        })?;
        t.perform()
            .map_err(|e| http::metadata_error(e, "GitHub metadata unavailable or over 16 MiB"))?;
    }
    match e.response_code()? {
        200 => {
            let data = jzon::parse(std::str::from_utf8(&body)?)?;
            parse_release(&target, &data)
        }
        429 => Err(format!("RATE_LIMITED 429 {}", limits.join(" ")).into()),
        403 if remaining_zero || has_retry_after => {
            Err(format!("RATE_LIMITED 403 {}", limits.join(" ")).into())
        }
        401 => Err("GitHub API unauthorized: check GITHUB_TOKEN".into()),
        403 => Err("GitHub API access denied".into()),
        404 => Err("GitHub release not found or requires GITHUB_TOKEN".into()),
        code => Err(format!("GitHub HTTP {code}").into()),
    }
}

fn parse_digest(v: &Value) -> Result<Option<Sha256Digest>> {
    if v.is_null() {
        return Ok(None);
    }
    let raw = v.as_str().ok_or("invalid asset digest")?;
    let hex = raw
        .strip_prefix("sha256:")
        .ok_or("unsupported asset digest algorithm")?;
    Ok(Some(hex.to_ascii_lowercase().parse()?))
}

fn parse_release(target: &ReleaseRef, v: &Value) -> Result<ReleaseInventory> {
    if v["draft"].as_bool() == Some(true) {
        return Err("draft GitHub releases are unsupported".into());
    }
    let tag_name = v["tag_name"].as_str().ok_or("missing tag_name")?;
    if tag_name != target.tag {
        return Err("release tag identity changed".into());
    }
    let prerelease = v["prerelease"].as_bool().unwrap_or(false);
    let canonical_html = format!(
        "https://github.com/{}/releases/tag/{}",
        target.repo,
        encode(&target.tag)
    );
    let html_url = match v["html_url"].as_str() {
        Some(u) if !u.contains('?') && http::host(u).ok() == Some("github.com") => u.to_owned(),
        _ => canonical_html,
    };
    if !v["assets"].is_array() {
        return Err("missing release assets".into());
    }
    let mut assets = vec![];
    for item in v["assets"].members() {
        let id = item["id"].as_u64().ok_or("missing asset id")?;
        let name = item["name"].as_str().ok_or("missing asset name")?;
        if name.contains('/') || name.parse::<RelativeFile>().is_err() {
            return Err("invalid release asset name".into());
        }
        let size = item["size"].as_u64().ok_or("missing asset size")?;
        let digest = parse_digest(&item["digest"])?;
        assets.push(ReleaseAsset {
            id,
            name: name.into(),
            size,
            digest,
        });
    }
    assets.sort_by(|a, b| a.name.cmp(&b.name));
    if assets.windows(2).any(|w| w[0].name == w[1].name) {
        return Err("duplicate release asset".into());
    }
    Ok(ReleaseInventory {
        repo: target.repo.clone(),
        tag: target.tag.clone(),
        html_url,
        prerelease,
        assets,
    })
}

#[derive(Default)]
struct TermsHeaders {
    status: u32,
    location: Option<String>,
    encoded: bool,
    limit: String,
    rate_limited: bool,
}

impl TermsHeaders {
    fn parse(&mut self, line: &[u8]) {
        if line.starts_with(b"HTTP/") {
            *self = Self::default();
            self.status = String::from_utf8_lossy(line)
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        }
        if let Some(v) = http::header(line, "location") {
            self.location = Some(v.into());
        }
        if let Some(v) = http::header(line, "content-encoding") {
            self.encoded = !v.eq_ignore_ascii_case("identity");
        }
        for key in [
            "X-RateLimit-Remaining",
            "X-RateLimit-Reset",
            "Retry-After",
            "RateLimit",
        ] {
            if let Some(v) = http::header(line, key) {
                if (key == "X-RateLimit-Remaining" && v == "0") || key == "Retry-After" {
                    self.rate_limited = true;
                }
                self.limit.push_str(&format!(" {key} {v:?}"));
            }
        }
    }
}

pub(crate) fn fetch_terms_with(
    repo: &str,
    tag: &str,
    asset: &ReleaseAsset,
    connect: impl Fn(&str) -> Result<Easy>,
) -> Result<(String, String)> {
    if !(1..=MAX_TERMS_BYTES as u64).contains(&asset.size) {
        return Err("terms asset must be between 1 byte and 1 MiB".into());
    }
    let origin = asset_url(repo, tag, &asset.name)?;
    let mut renewed = false;
    'request: loop {
        let mut url = origin.clone();
        for hop in 0..6 {
            let mut easy = connect(&url)?;
            easy.timeout(Duration::from_secs(45))?;
            let mut headers = List::new();
            headers.append("Accept-Encoding: identity")?;
            easy.http_headers(headers)?;

            let response = RefCell::new(TermsHeaders::default());
            let mut body = vec![];
            let mut too_large = false;
            let performed = {
                let mut t = easy.transfer();
                t.header_function(|line| {
                    response.borrow_mut().parse(line);
                    true
                })?;
                t.write_function(|chunk| {
                    if response.borrow().status != 200 {
                        return Ok(chunk.len());
                    }
                    if body.len() + chunk.len() > MAX_TERMS_BYTES {
                        too_large = true;
                        return Ok(0);
                    }
                    body.extend_from_slice(chunk);
                    Ok(chunk.len())
                })?;
                t.perform()
            };
            if too_large {
                return Err("terms asset exceeds 1 MiB".into());
            }
            if let Some(message) = performed.as_ref().err().and_then(http::certificate_error) {
                return Err(message.into());
            }
            let r = response.into_inner();
            match r.status {
                301 | 302 | 303 | 307 | 308 => {
                    url = transfer::redirect(
                        &origin,
                        &url,
                        r.location.as_deref().ok_or("missing Location")?,
                    )?;
                    continue;
                }
                401 | 403 if hop > 0 && !renewed && http::host(&url)? != http::host(&origin)? => {
                    renewed = true;
                    continue 'request;
                }
                429 => return Err(format!("RATE_LIMITED 429{}", r.limit).into()),
                403 if r.rate_limited => {
                    return Err(format!("RATE_LIMITED 403{}", r.limit).into());
                }
                200 => {
                    performed.map_err(|_| "terms download failed")?;
                    if r.encoded {
                        return Err("unexpected content encoding".into());
                    }
                    if body.len() as u64 != asset.size {
                        return Err("INTEGRITY_MISMATCH: terms size mismatch".into());
                    }
                    if let Some(expected) = &asset.digest
                        && Sha256Digest::from_bytes(&body) != *expected
                    {
                        return Err("INTEGRITY_MISMATCH: terms digest mismatch".into());
                    }
                    let text = String::from_utf8(body)?;
                    if text.trim().is_empty() {
                        return Err("empty terms".into());
                    }
                    return Ok((origin, text));
                }
                code => return Err(format!("GitHub terms HTTP {code}").into()),
            }
        }
        return Err("too many redirects".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    fn serve(responses: Vec<String>) -> (std::net::SocketAddr, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut seen = vec![];
            for reply in responses {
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
                seen.push(req);
                conn.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });
        (addr, handle)
    }

    fn connect_local(addr: std::net::SocketAddr) -> impl Fn(&str) -> Result<Easy> {
        move |url| {
            let path = url
                .strip_prefix("https://")
                .and_then(|s| s.split_once('/'))
                .map_or("/", |(_, p)| p);
            let mut e = Easy::new();
            e.proxy("")?;
            e.url(&format!("http://{addr}/{path}"))?;
            Ok(e)
        }
    }

    #[test]
    fn parses_valid_and_rejects_missing_tag_refs() {
        assert_eq!(
            ReleaseRef::parse("github:owner/repo@v1.0.0").unwrap(),
            ReleaseRef {
                repo: "owner/repo".into(),
                tag: "v1.0.0".into(),
            }
        );
        for bad in [
            "owner/repo@v1.0.0",
            "github:owner/repo",
            "github:owner/repo@",
            "github:bare@v1.0.0",
            "github:owner/repo@../v1",
        ] {
            assert!(ReleaseRef::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn inspects_digest_present_and_null_and_sends_token_only_to_api() {
        let digest = Sha256Digest::from_bytes(b"weights");
        let body = format!(
            r#"{{
                "tag_name": "v1.0.0",
                "draft": false,
                "prerelease": false,
                "html_url": "https://github.com/demo/repo/releases/tag/v1.0.0",
                "assets": [
                    {{"id": 1, "name": "model.onnx", "size": 7, "digest": "sha256:{digest}"}},
                    {{"id": 2, "name": "config.json", "size": 2, "digest": null}}
                ]
            }}"#
        );
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (addr, server) = serve(vec![reply]);
        let inv = inspect_with(
            "github:demo/repo@v1.0.0",
            Some("ghp_secret123"),
            connect_local(addr),
        )
        .unwrap();
        let reqs = server.join().unwrap();
        assert!(reqs[0].contains("GET /repos/demo/repo/releases/tags/v1.0.0"));
        assert!(reqs[0].contains("Authorization: Bearer ghp_secret123"));
        assert_eq!(inv.assets.len(), 2);
        assert_eq!(inv.assets[0].name, "config.json");
        assert_eq!(inv.assets[0].digest, None);
        assert_eq!(
            inv.assets[0].provenance(),
            HashProvenance::ComputedOnDownload
        );
        assert_eq!(inv.assets[1].name, "model.onnx");
        assert_eq!(inv.assets[1].digest, Some(digest));
        assert_eq!(inv.assets[1].provenance(), HashProvenance::SourceApi);
        let summary = inv.summary();
        assert!(summary.contains("source-api"));
        assert!(summary.contains("computed-on-download"));
        assert!(!summary.contains("ghp_secret123"));
    }

    #[test]
    fn rejects_non_sha256_digest_and_reports_rate_limits_honestly() {
        let bad_digest = r#"{
            "tag_name": "v1.0.0",
            "draft": false,
            "prerelease": false,
            "assets": [{"id": 1, "name": "model.onnx", "size": 7, "digest": "md5:0123456789abcdef0123456789abcdef"}]
        }"#;
        let (addr, server) = serve(vec![format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{bad_digest}",
            bad_digest.len()
        )]);
        assert!(inspect_with("github:demo/repo@v1.0.0", None, connect_local(addr)).is_err());
        server.join().unwrap();

        let (addr, server) = serve(vec![
            "HTTP/1.1 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 1700000000\r\nContent-Length: 0\r\n\r\n".into(),
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 60\r\nContent-Length: 0\r\n\r\n".into(),
        ]);
        let err403 = inspect_with("github:demo/repo@v1.0.0", None, connect_local(addr))
            .unwrap_err()
            .to_string();
        assert!(err403.contains("RATE_LIMITED 403"), "{err403}");
        assert!(err403.contains("X-RateLimit-Remaining"), "{err403}");
        let err429 = inspect_with("github:demo/repo@v1.0.0", None, connect_local(addr))
            .unwrap_err()
            .to_string();
        assert!(err429.contains("RATE_LIMITED 429"), "{err429}");
        assert!(err429.contains("Retry-After"), "{err429}");
        server.join().unwrap();
    }

    #[test]
    fn terms_fetch_follows_allowed_redirect_renews_once_and_never_leaks_signed_url() {
        let terms_body = "Custom model terms: non-commercial only.\n";
        let digest = Sha256Digest::from_bytes(terms_body.as_bytes());
        let asset = ReleaseAsset {
            id: 10,
            name: "TERMS.txt".into(),
            size: terms_body.len() as u64,
            digest: Some(digest),
        };
        let signed_loc = "https://release-assets.githubusercontent.com/blob/10?sig=TOP_SECRET_SIG";
        let redirect_reply =
            format!("HTTP/1.1 302 Found\r\nLocation: {signed_loc}\r\nContent-Length: 0\r\n\r\n");
        let ok_reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{terms_body}",
            terms_body.len()
        );
        let (addr, server) = serve(vec![
            redirect_reply.clone(),
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n".into(),
            redirect_reply,
            ok_reply,
        ]);
        let urls = Arc::new(Mutex::new(vec![]));
        let urls_ref = Arc::clone(&urls);
        let (origin, text) = fetch_terms_with("demo/repo", "v1.0.0", &asset, move |u| {
            urls_ref.lock().unwrap().push(u.to_owned());
            connect_local(addr)(u)
        })
        .unwrap();
        let reqs = server.join().unwrap();
        assert_eq!(text, terms_body);
        assert_eq!(
            origin,
            "https://github.com/demo/repo/releases/download/v1.0.0/TERMS.txt"
        );
        assert!(!origin.contains("TOP_SECRET_SIG"));
        assert!(reqs.iter().all(|r| !r.contains("Authorization:")));
        assert_eq!(urls.lock().unwrap().len(), 4);

        // Untrusted redirect host is rejected and signed query is never echoed.
        let (addr, server) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: https://evil.example/terms?sig=LEAK_ME\r\nContent-Length: 0\r\n\r\n".into(),
        ]);
        let err = fetch_terms_with("demo/repo", "v1.0.0", &asset, connect_local(addr))
            .unwrap_err()
            .to_string();
        assert!(err.contains("unexpected redirect host"), "{err}");
        assert!(!err.contains("LEAK_ME"), "{err}");
        server.join().unwrap();
    }
}
