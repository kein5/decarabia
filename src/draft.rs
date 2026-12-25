//! Reviewable Hub metadata. A draft cannot be installed as a lock.
use crate::{integrity::Sha256Digest, manifest::RelativeFile};
use std::{collections::BTreeMap, path::Path};

pub const UNKNOWN: &str = "LicenseRef-Unknown";
pub const RELEASE_TERMS: &str = "LicenseRef-GitHub-Release-Terms";
pub const DISCLOSURE: &str =
    "UNKNOWN TERMS: no verified license text. This acknowledgement grants no rights.";

/// Three-tier origin of an artifact's SHA-256 digest.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HashProvenance {
    /// Guaranteed by the distribution protocol itself (such as a content-addressed digest).
    SourceGuaranteed,
    /// Reported by the upstream REST API metadata.
    SourceApi,
    /// Upstream supplied no digest; Decarabia computed SHA-256 after download.
    ComputedOnDownload,
}

impl HashProvenance {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "source-guaranteed" => Some(Self::SourceGuaranteed),
            "source-api" | "hub-api" => Some(Self::SourceApi),
            "first-download" => Some(Self::ComputedOnDownload),
            _ => None,
        }
    }

    pub const fn as_lock_str(self) -> &'static str {
        match self {
            Self::SourceGuaranteed => "source-guaranteed",
            Self::SourceApi => "source-api",
            Self::ComputedOnDownload => "first-download",
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::SourceGuaranteed => "source-guaranteed",
            Self::SourceApi => "source-api",
            Self::ComputedOnDownload => "computed-on-download",
        }
    }
}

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
        if self.size == 0 || self.path.parse::<RelativeFile>().is_err() {
            return Kind::Excluded;
        }
        let Some(extension) = Path::new(&self.path)
            .extension()
            .and_then(|ext| ext.to_str())
        else {
            return Kind::Excluded;
        };
        match extension.to_ascii_lowercase().as_str() {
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
    pub fn provenance(&self) -> HashProvenance {
        if self.expected.is_some() {
            HashProvenance::SourceApi
        } else {
            HashProvenance::ComputedOnDownload
        }
    }
    pub fn pin(&self, actual: Sha256Digest) -> Result<Sha256Digest, &'static str> {
        if self.expected.as_ref().is_some_and(|d| d != &actual) {
            return Err("INTEGRITY_MISMATCH");
        }
        Ok(actual)
    }
}
const PICKLE_REJECTED: &str =
    "pickle files are rejected; supported formats are safetensors, onnx, or gguf";
const NO_SUPPORTED_WEIGHTS_PICKLE: &str = "no supported weights found: pickle files are rejected; supported formats are safetensors, onnx, or gguf";
const NO_SUPPORTED_WEIGHTS: &str =
    "no supported weights found: supported formats are safetensors, onnx, or gguf";

pub(crate) fn unsupported_weights_reason(files: &[Candidate]) -> Option<&'static str> {
    if files.iter().any(|f| f.kind() == Kind::Weights) {
        return None;
    }
    if files
        .iter()
        .any(|f| crate::catalog::is_pickle_file(&f.path))
    {
        Some(NO_SUPPORTED_WEIGHTS_PICKLE)
    } else {
        Some(NO_SUPPORTED_WEIGHTS)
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
            Some(s) if s.trim().is_empty() => {
                return Err("unsupported file or empty role");
            }
            Some(_) if crate::catalog::is_pickle_file(&file.path) => {
                return Err(PICKLE_REJECTED);
            }
            Some(_) if file.kind() == Kind::Excluded => {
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
        if let Some(reason) = unsupported_weights_reason(files) {
            return Err(reason);
        }
        return Err("select supported weights explicitly");
    }
    Ok(output)
}

/// Require explicit file selection for sources without model-level packaging (such as GitHub Releases).
pub fn select_explicit<'a>(
    files: &'a [Candidate],
    roles: &BTreeMap<String, String>,
) -> Result<Vec<(&'a Candidate, String)>, &'static str> {
    if roles.is_empty() {
        if let Some(reason) = unsupported_weights_reason(files) {
            return Err(reason);
        }
        return Err("explicit file selection required: pass --file ASSET=ROLE");
    }
    if roles.keys().any(|k| !files.iter().any(|f| &f.path == k)) {
        return Err("unknown file");
    }
    let mut output = vec![];
    for file in files {
        let Some(role) = roles.get(&file.path) else {
            continue;
        };
        if role == "skip" {
            continue;
        }
        if role.trim().is_empty() {
            return Err("unsupported file or empty role");
        }
        if crate::catalog::is_pickle_file(&file.path) {
            return Err(PICKLE_REJECTED);
        }
        if file.kind() == Kind::Excluded {
            return Err("unsupported file or empty role");
        }
        output.push((file, role.clone()));
    }
    if !output
        .iter()
        .any(|(f, r)| r == "weights" && f.kind() == Kind::Weights)
    {
        if let Some(reason) = unsupported_weights_reason(files) {
            return Err(reason);
        }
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

    fn candidate(path: &str) -> Candidate {
        Candidate {
            path: path.into(),
            size: 1,
            expected: None,
        }
    }

    #[test]
    fn extensionless_names_do_not_compete_with_real_weights() {
        let files = ["onnx", ".onnx", "v1.0/onnx", "model.ONNX", "config.json"].map(candidate);
        let selected = select(&files, &BTreeMap::new()).unwrap();
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].0.path, "model.ONNX");
        assert_eq!(selected[1].0.path, "config.json");
    }

    #[test]
    fn extensionless_companions_are_not_download_candidates() {
        let files = ["model.gguf", "json", "data", "dir/.json"].map(candidate);
        let selected = select(&files, &BTreeMap::new()).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].0.path, "model.gguf");
    }

    #[test]
    fn explicit_weights_need_a_file_extension() {
        for path in ["onnx", "GGUF", "safetensors", ".onnx"] {
            let roles = BTreeMap::from([(path.into(), "weights".into())]);
            assert!(
                select_explicit(&[candidate(path)], &roles).is_err(),
                "{path}"
            );
        }
        let roles = BTreeMap::from([("model.safetensors".into(), "weights".into())]);
        assert!(select_explicit(&[candidate("model.safetensors")], &roles).is_ok());
    }
}
