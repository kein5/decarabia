use super::PinError;
use toml::Table;

pub(super) fn reject_unapproved(table: &Table) -> Result<(), PinError> {
    let invalid = |section, field: &str| PinError::InvalidField {
        section,
        field: field.into(),
    };
    for variant in table["variants"].as_array().expect("validated variants") {
        let format = variant["format"].as_str().expect("validated format").trim();
        let name = format.strip_prefix('.').unwrap_or(format);
        if is_pickle(uncompressed(name)) || name.eq_ignore_ascii_case("bin") {
            return Err(invalid("variants", "format"));
        }
        let allow_bin = ["onnx", "safetensors", "gguf"]
            .iter()
            .any(|known| format.eq_ignore_ascii_case(known));
        for artifact in variant["artifacts"]
            .as_array()
            .expect("validated artifacts")
        {
            if blocked_file(
                artifact["path"].as_str().expect("validated path"),
                allow_bin,
            ) {
                return Err(invalid("artifacts", "path"));
            }
            let source = &artifact["source"];
            let (field, blocked) = match source["kind"].as_str().expect("validated source kind") {
                "https" => (
                    "url",
                    blocked_url(source["url"].as_str().expect("validated URL"), allow_bin),
                ),
                "huggingface" => (
                    "file",
                    blocked_file(source["file"].as_str().expect("validated file"), allow_bin),
                ),
                "github-release" => (
                    "asset",
                    blocked_file(
                        source["asset"].as_str().expect("validated asset"),
                        allow_bin,
                    ),
                ),
                _ => return Err(invalid("source", "kind")),
            };
            if blocked {
                return Err(invalid("source", field));
            }
        }
    }
    Ok(())
}

fn is_pickle(format: &str) -> bool {
    ["pkl", "pickle", "pt", "pth", "ckpt"]
        .iter()
        .any(|ext| format.eq_ignore_ascii_case(ext))
}

/// Strip the archive and compression suffixes that can follow a pickle name.
fn uncompressed(mut name: &str) -> &str {
    while let Some((stem, ext)) = name.rsplit_once('.')
        && [
            "tar", "tgz", "tbz2", "txz", "tzst", "zip", "gz", "bz2", "xz", "zst", "z", "lzma",
            "lz4",
        ]
        .iter()
        .any(|suffix| ext.eq_ignore_ascii_case(suffix))
    {
        name = stem;
    }
    name
}

fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, ext)| ext)
}

fn blocked_file(path: &str, allow_bin: bool) -> bool {
    extension(uncompressed(path)).is_some_and(is_pickle)
        || (!allow_bin && extension(path).is_some_and(|ext| ext.eq_ignore_ascii_case("bin")))
}

fn blocked_url(url: &str, allow_bin: bool) -> bool {
    let base = url.split(['?', '#']).next().unwrap_or_default();
    let Some((_, path)) = base
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
    else {
        return false;
    };
    let name = path.rsplit('/').next().unwrap_or_default();
    if !name.contains('%') {
        return blocked_file(name, allow_bin);
    }
    let mut decoded = Vec::with_capacity(name.len());
    let mut bytes = name.as_bytes();
    while let Some((&byte, rest)) = bytes.split_first() {
        if byte == b'%'
            && let [hi, lo, tail @ ..] = rest
            && let Some(high) = char::from(*hi).to_digit(16)
            && let Some(low) = char::from(*lo).to_digit(16)
        {
            decoded.push((high * 16 + low) as u8);
            bytes = tail;
        } else {
            decoded.push(byte);
            bytes = rest;
        }
    }
    blocked_file(&String::from_utf8_lossy(&decoded), allow_bin)
}
