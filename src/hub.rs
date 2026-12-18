//! Synchronous Hub discovery. Search never sends credentials.
pub(crate) mod http;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub struct Query<'a> {
    pub search: &'a str,
    pub task: Option<&'a str>,
    pub language: Option<&'a str>,
    pub license: Option<&'a str>,
    /// Parameter range, e.g. min:1M,max:1B. This is not a byte count.
    pub parameters: Option<&'a str>,
}
pub struct Hit {
    pub id: String,
    pub task: Option<String>,
    pub gated: String,
    pub tags: Vec<String>,
}
pub struct Page {
    pub hits: Vec<Hit>,
    pub next: Option<String>,
}
pub(crate) fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char)
        } else {
            use std::fmt::Write;
            write!(out, "%{b:02X}").unwrap()
        }
    }
    out
}
impl Query<'_> {
    fn params(&self) -> String {
        let mut p = format!(
            "search={}&limit=25&expand=gated&expand=pipeline_tag&expand=tags",
            encode(self.search)
        );
        for (key, value) in [
            ("pipeline_tag", self.task),
            ("filter", self.language),
            ("num_parameters", self.parameters),
        ] {
            if let Some(v) = value {
                p.push_str(&format!("&{key}={}", encode(v)))
            }
        }
        if let Some(v) = self.license {
            p.push_str(&format!("&filter=license%3A{}", encode(v)))
        }
        p
    }
}
pub fn search(query: &Query) -> Result<Page> {
    page(&query.params())
}
pub fn page(params: &str) -> Result<Page> {
    let (body, next) = http::metadata(&format!("https://huggingface.co/api/models?{params}"))?;
    let rows = jzon::parse(std::str::from_utf8(&body)?)?;
    if !rows.is_array() {
        return Err("invalid search response".into());
    }
    let mut hits = vec![];
    for v in rows.members() {
        hits.push(Hit {
            id: v["id"].as_str().ok_or("missing repo")?.into(),
            task: v["pipeline_tag"].as_str().map(String::from),
            gated: match v["gated"].as_str() {
                _ if v["gated"].as_bool() == Some(false) => "public",
                Some(mode) if mode == "auto" || mode == "manual" => mode,
                _ => "unknown",
            }
            .into(),
            tags: v["tags"]
                .members()
                .filter_map(|t| t.as_str().map(String::from))
                .collect(),
        })
    }
    Ok(Page { hits, next })
}
pub fn search_cli(name: &str, args: &[&str]) -> Result<String> {
    let mut q = Query {
        search: name,
        ..Default::default()
    };
    for a in args.chunks(2) {
        match a {
            ["--task", s] => q.task = Some(s),
            ["--language", s] => q.language = Some(s),
            ["--license", s] => q.license = Some(s),
            ["--size", s] => q.parameters = Some(s),
            _ => {
                return Err(
                    "expected --task, --language, --license or --size min:1M,max:1B".into(),
                );
            }
        }
    }
    Ok(search(&q)?
        .hits
        .iter()
        .map(|h| {
            format!(
                "{} {} gated={}",
                h.id.escape_debug(),
                h.task.as_deref().unwrap_or("-").escape_debug(),
                h.gated
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}
#[test]
fn filters_are_encoded() {
    let p = Query {
        search: "a&b",
        task: Some("translation"),
        language: Some("ja"),
        license: Some("mit"),
        parameters: Some("max:1B"),
    }
    .params();
    assert!(p.starts_with("search=a%26b&"));
    assert!(p.ends_with(
        "pipeline_tag=translation&filter=ja&num_parameters=max%3A1B&filter=license%3Amit"
    ));
}

pub(crate) mod inventory;
pub use inventory::{Inventory, inspect};
