//! Reviewable Hub metadata. A draft cannot be installed as a lock.
use crate::{integrity::Sha256Digest, manifest::RelativeFile};
use std::collections::BTreeMap;

pub const UNKNOWN: &str = "LicenseRef-Unknown";
pub const DISCLOSURE: &str =
    "UNKNOWN TERMS: no verified license text. This acknowledgement grants no rights.";

#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: String,
    pub size: u64,
    pub expected: Option<Sha256Digest>,
}
#[derive(Debug, PartialEq)]
pub enum Kind {
    Weights,
    Support,
    Excluded,
}
impl Candidate {
    pub fn kind(&self) -> Kind {
        let path = self.path.to_ascii_lowercase();
        if self.size == 0 || self.path.parse::<RelativeFile>().is_err() {
            return Kind::Excluded;
        }
        match path.rsplit('.').next().unwrap() {
            "safetensors" | "onnx" | "gguf" => Kind::Weights,
            "json" | "txt" | "vocab" | "spm" | "model" | "data" | "tiktoken" | "onnx_data" => {
                Kind::Support
            }
            _ => Kind::Excluded,
        }
    }
    pub fn origin(&self) -> &'static str {
        if self.expected.is_some() {
            "hub-api"
        } else {
            "first-download"
        }
    }
    pub fn pin(&self, actual: Sha256Digest) -> Result<Sha256Digest, &'static str> {
        if self.expected.as_ref().is_some_and(|d| d != &actual) {
            return Err("INTEGRITY_MISMATCH");
        }
        Ok(actual)
    }
}
/// Explicit roles override suggestions, including exclusion with "skip".
pub fn select<'a>(
    files: &'a [Candidate],
    roles: &BTreeMap<String, String>,
) -> Result<Vec<(&'a Candidate, String)>, &'static str> {
    let multiple = files.iter().filter(|f| f.kind() == Kind::Weights).count() > 1;
    if roles.keys().any(|k| !files.iter().any(|f| &f.path == k)) {
        return Err("unknown file");
    }
    let mut output = vec![];
    for file in files {
        let role = match roles.get(&file.path) {
            Some(s) if s == "skip" => continue,
            Some(s) if s.trim().is_empty() || file.kind() == Kind::Excluded => {
                return Err("unsupported file or empty role");
            }
            Some(s) => s.as_str(),
            None => match file.kind() {
                Kind::Weights if multiple => continue,
                Kind::Weights => "weights",
                Kind::Support => "support",
                Kind::Excluded => continue,
            },
        };
        output.push((file, role.to_owned()));
    }
    if !output
        .iter()
        .any(|(f, r)| r == "weights" && f.kind() == Kind::Weights)
    {
        return Err("select supported weights explicitly");
    }
    Ok(output)
}

pub fn approve(
    digest: &str,
    unknown: bool,
    accept: Option<&str>,
    accept_unknown: Option<&str>,
) -> Result<(), String> {
    if accept != Some(digest) {
        return Err(format!("CONSENT_REQUIRED --accept {digest}"));
    }
    if unknown && accept_unknown != Some(digest) {
        return Err(format!("UNKNOWN_TERMS --accept-unknown {digest}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_and_provenance() {
        let files = [
            "a.onnx",
            "b.onnx",
            "config.json",
            "model.pth",
            "foo.PKL",
            "code.py",
            "pytorch_model.bin",
        ]
        .map(|p| Candidate {
            path: p.into(),
            size: 1,
            expected: None,
        });
        assert!(select(&files, &BTreeMap::new()).is_err());
        let mut roles = BTreeMap::from([("b.onnx".into(), "weights".into())]);
        assert_eq!(select(&files, &roles).unwrap().len(), 2);
        roles.insert("model.pth".into(), "weights".into());
        assert!(select(&files, &roles).is_err());
        let mut f = files[0].clone();
        let d = Sha256Digest::from_bytes(b"a");
        assert_eq!(f.origin(), "first-download");
        f.expected = Some(f.pin(d).unwrap());
        assert_eq!(f.origin(), "hub-api");
        assert!(f.pin(Sha256Digest::from_bytes(b"b")).is_err());
    }
    #[test]
    fn separate_consent() {
        assert!(approve("x", true, Some("x"), None).is_err());
        assert!(approve("x", true, Some("x"), Some("y")).is_err());
        assert!(approve("x", true, Some("x"), Some("x")).is_ok());
    }
}
