use super::*;
use crate::{draft::Candidate, manifest::RelativeFile};
use jzon::JsonValue as Value;

pub struct Inventory {
    pub repo: String,
    pub revision: String,
    pub gated: bool,
    pub private: bool,
    pub files: Vec<Candidate>,
    pub tags: Vec<String>,
    pub task: Option<String>,
    pub languages: Vec<String>,
    pub license: Option<String>,
}

pub fn inspect(reference: &str) -> Result<Inventory> {
    let (repo, revision) = reference
        .split_once('@')
        .map_or((reference, None), |(r, s)| (r, Some(s)));
    if !crate::catalog::is_hub_repo(repo)
        || revision.is_some_and(|s| s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("expected repo or repo@full-commit".into());
    }
    let suffix = revision
        .map(|s| format!("/revision/{s}"))
        .unwrap_or_default();
    let url = format!("https://huggingface.co/api/models/{repo}{suffix}?blobs=true");
    let mut reply = http::get(&url, None)?;
    let authenticated =
        matches!(reply, http::Reply::Denied) && std::env::var_os("HF_TOKEN").is_some();
    if authenticated {
        reply = http::get(&url, Some(&http::hf_authorization()?))?;
    }
    let http::Reply::Body(bytes, _) = reply else {
        return Err(http::DENIED.into());
    };
    let data: Value = jzon::parse(std::str::from_utf8(&bytes)?)?;
    let inv = parse(&data)?;
    if inv.repo != repo || revision.is_some_and(|r| r != inv.revision) {
        return Err("repository identity changed".into());
    }
    if inv.private != authenticated {
        return Err("repository visibility does not match access".into());
    }
    Ok(inv)
}
fn strings(v: &Value) -> Result<Vec<String>> {
    match v {
        Value::Null => Ok(vec![]),
        _ if v.is_string() => Ok(vec![v.as_str().unwrap().into()]),
        _ if v.is_array() => v
            .members()
            .map(|e| {
                e.as_str()
                    .map(String::from)
                    .ok_or_else(|| "invalid string".into())
            })
            .collect(),
        _ => Err("invalid metadata list".into()),
    }
}
fn parse(v: &Value) -> Result<Inventory> {
    let repo = v["id"].as_str().ok_or("missing id")?;
    let sha = v["sha"].as_str().ok_or("missing commit")?;
    if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("unsupported commit".into());
    }
    let private = v["private"]
        .as_bool()
        .ok_or("unknown repository visibility")?;
    let gated = match v["gated"].as_str() {
        Some("auto" | "manual") => true,
        _ if v["gated"] == false => false,
        _ => return Err("unknown access policy".into()),
    };
    let mut files = vec![];
    if !v["siblings"].is_array() {
        return Err("missing inventory".into());
    }
    for item in v["siblings"].members() {
        let path = item["rfilename"].as_str().ok_or("missing name")?;
        let size = item["size"].as_u64().ok_or("missing size")?;
        let expected = if item["lfs"].is_null() {
            None
        } else {
            if item["lfs"]["size"].as_u64() != Some(size) {
                return Err("conflicting LFS sizes".into());
            }
            Some(
                item["lfs"]["sha256"]
                    .as_str()
                    .ok_or("missing LFS digest")?
                    .parse()?,
            )
        };
        files.push(Candidate {
            path: path.into(),
            size,
            expected,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if files.windows(2).any(|w| w[0].path == w[1].path) {
        return Err("duplicate file".into());
    }
    Ok(Inventory {
        repo: repo.into(),
        revision: sha.into(),
        gated,
        private,
        files,
        task: v["pipeline_tag"].as_str().map(String::from),
        languages: strings(&v["cardData"]["language"])?,
        tags: strings(&v["tags"])?,
        license: v["cardData"]["license"].as_str().map(String::from),
    })
}
impl Inventory {
    pub fn requires_token(&self) -> bool {
        self.gated || self.private
    }
    pub(crate) fn review_policy(&self) -> String {
        let private = if self.private { "private=true\n" } else { "" };
        format!("gated={}\n{private}", self.gated)
    }
    pub fn summary(&self) -> String {
        use std::fmt::Write;
        let private = if self.private { " private=true" } else { "" };
        let mut s = format!(
            "{}@{} gated={}{private} task={:?} license={:?}\n",
            self.repo, self.revision, self.gated, self.task, self.license
        );
        for f in &self.files {
            writeln!(s, "{:?} {} {:?} {}", f.kind(), f.size, f.path, f.origin()).unwrap();
        }
        if let Some(reason) = crate::draft::unsupported_weights_reason(&self.files) {
            writeln!(s, "note: {reason}").unwrap();
        }
        s
    }
    pub(crate) fn terms(&self) -> Result<(String, String, String)> {
        let base = format!(
            "https://huggingface.co/{}/raw/{}/",
            self.repo, self.revision
        );
        let names = self
            .files
            .iter()
            .filter(|f| {
                matches!(
                    f.path.to_ascii_lowercase().as_str(),
                    "license" | "license.md" | "license.txt" | "copying"
                )
            })
            .collect::<Vec<_>>();
        if let [f] = names.as_slice()
            && f.expected.is_none()
            && (1..=1048576).contains(&f.size)
            && !self.requires_token()
            && let Some(id) = self.license.as_deref().and_then(|s| match s {
                "mit" => Some("MIT"),
                "apache-2.0" => Some("Apache-2.0"),
                "bsd-3-clause" => Some("BSD-3-Clause"),
                _ => None,
            })
        {
            let url = format!("{base}{}", f.path);
            let (body, _) = http::metadata(&url)?;
            if body.len() as u64 != f.size || body.starts_with(b"version https://git-lfs") {
                return Err("invalid license response".into());
            }
            let body = String::from_utf8(body)?;
            if body.trim().is_empty() {
                return Err("empty terms".into());
            }
            return Ok((id.into(), url, body));
        }
        Ok((
            crate::draft::UNKNOWN.into(),
            format!(
                "https://huggingface.co/{}/tree/{}",
                self.repo, self.revision
            ),
            crate::draft::DISCLOSURE.into(),
        ))
    }
}
pub(crate) fn url(repo: &str, revision: &str, file: &str) -> Result<String> {
    file.parse::<RelativeFile>()?;
    let path = file.split('/').map(encode).collect::<Vec<_>>().join("/");
    Ok(format!(
        "https://huggingface.co/{repo}/resolve/{revision}/{path}"
    ))
}
#[test]
fn details_reject_incomplete_lfs_and_unknown_access() {
    let mut v = jzon::parse(r#"{"id":"a/b","sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","private":false,"gated":false,"siblings":[{"rfilename":"a.onnx","size":10}]}"#).unwrap();
    assert!(parse(&v).unwrap().files[0].expected.is_none());
    v["siblings"][0]["lfs"] = jzon::parse(r#"{"size":10}"#).unwrap();
    assert!(parse(&v).is_err());
    v["siblings"] = Value::new_array();
    v["gated"] = Value::Null;
    assert!(parse(&v).is_err());
}
#[test]
fn visibility_is_explicit_and_reviewed_apart_from_gating() {
    let repo = |private: &str, gated: &str| {
        jzon::parse(&format!(
            r#"{{"id":"a/b","sha":"{}","private":{private},"gated":{gated},"siblings":[{{"rfilename":"LICENSE","size":3}}],"cardData":{{"license":"mit"}}}}"#,
            "a".repeat(40)
        ))
        .unwrap()
    };
    for private in ["null", "\"false\"", "0", "\"true\""] {
        assert!(parse(&repo(private, "false")).is_err(), "{private}");
    }
    let mut missing = repo("false", "false");
    missing.remove("private");
    assert!(parse(&missing).is_err());

    let public = parse(&repo("false", "false")).unwrap();
    let gated = parse(&repo("false", "\"manual\"")).unwrap();
    let private = parse(&repo("true", "false")).unwrap();
    let both = parse(&repo("true", "\"auto\"")).unwrap();
    assert!(both.private && both.gated && both.requires_token());
    assert_eq!(both.review_policy(), "gated=true\nprivate=true\n");
    assert_eq!(
        [
            public.review_policy(),
            gated.review_policy(),
            private.review_policy()
        ],
        [
            "gated=false\n",
            "gated=true\n",
            "gated=false\nprivate=true\n"
        ]
    );
    assert_eq!(
        [
            public.requires_token(),
            gated.requires_token(),
            private.requires_token()
        ],
        [false, true, true]
    );
    assert!(!public.summary().contains("private") && !gated.summary().contains("private"));
    assert!(private.summary().contains(" gated=false private=true "));
    let (expression, _, body) = private.terms().unwrap();
    assert_eq!(
        (expression.as_str(), body.as_str()),
        (crate::draft::UNKNOWN, crate::draft::DISCLOSURE)
    );
}
