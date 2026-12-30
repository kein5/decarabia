use super::*;
use curl::easy::{Easy, List};
use std::{
    net::{Ipv4Addr, ToSocketAddrs},
    time::Duration,
};

fn public(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_loopback()
        || ip.is_link_local()
        || ip.is_private()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || matches!(
            (a, b, c),
            (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
        ))
}
pub(crate) fn host(url: &str) -> Result<&str> {
    let raw = url.strip_prefix("https://").ok_or("HTTPS required")?;
    let h = raw.split('/').next().unwrap();
    if !h.contains('.')
        || h.split('.').any(|p| {
            p.is_empty()
                || p.starts_with('-')
                || p.ends_with('-')
                || !p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || !h
            .rsplit('.')
            .next()
            .unwrap()
            .bytes()
            .all(|c| c.is_ascii_alphabetic())
        || url
            .bytes()
            .any(|c| !c.is_ascii_graphic() || matches!(c, b'\\' | b'#'))
    {
        return Err("unsupported HTTPS address".into());
    }
    Ok(h)
}

#[cfg(test)]
thread_local! {pub(crate) static MOCK:std::cell::Cell<Option<std::net::SocketAddr>>=const{std::cell::Cell::new(None)};}
pub(crate) fn connection(url: &str) -> Result<Easy> {
    #[cfg(test)]
    if let Some(address) = MOCK.get() {
        let mut e = Easy::new();
        e.proxy("")?;
        e.url(&format!(
            "http://{address}/{}",
            url.strip_prefix("https://").unwrap()
        ))?;
        e.timeout(Duration::from_secs(5))?;
        return Ok(e);
    }
    let name = host(url)?;
    let ip = (name, 443)
        .to_socket_addrs()?
        .find_map(|a| match a.ip() {
            std::net::IpAddr::V4(ip) if public(ip) => Some(ip),
            _ => None,
        })
        .ok_or("no permitted public IPv4 address")?;
    let mut addresses = List::new();
    addresses.append(&format!("{name}:443:{ip}"))?;
    let mut e = Easy::new();
    e.proxy("")?;
    e.resolve(addresses)?;
    e.url(url).map_err(|_| "invalid HTTPS address")?;
    e.connect_timeout(Duration::from_secs(12))?;
    e.low_speed_limit(1)?;
    e.low_speed_time(Duration::from_secs(30))?;
    e.useragent("decarabia")?;
    Ok(e)
}
pub(crate) fn header<'a>(line: &'a [u8], name: &str) -> Option<&'a str> {
    let (k, v) = std::str::from_utf8(line).ok()?.split_once(':')?;
    k.eq_ignore_ascii_case(name).then(|| v.trim())
}

pub(crate) fn certificate_error(error: &curl::Error) -> Option<&'static str> {
    if error.is_peer_failed_verification() {
        return Some("Could not verify the server certificate.");
    }
    error.is_ssl_cacert_badfile().then_some(
        "Could not load CA certificates. Check that the system CA bundle is installed and readable.",
    )
}

pub(crate) fn metadata_error(error: curl::Error, fallback: &'static str) -> &'static str {
    certificate_error(&error).unwrap_or(fallback)
}

pub(super) const DENIED: &str = "Hub repository unavailable or requires approval";

pub(crate) fn hf_authorization() -> Result<String> {
    let token = std::env::var("HF_TOKEN").map_err(|_| "Hub approval and HF_TOKEN required")?;
    if token.len() <= 3
        || !token.starts_with("hf_")
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("invalid HF_TOKEN".into());
    }
    Ok(format!("Authorization: Bearer {token}"))
}

pub(super) enum Reply {
    Body(Vec<u8>, Option<String>),
    Denied,
}

pub(super) fn metadata(url: &str) -> Result<(Vec<u8>, Option<String>)> {
    match get(url, None)? {
        Reply::Body(body, next) => Ok((body, next)),
        Reply::Denied => Err(DENIED.into()),
    }
}

pub(super) fn get(url: &str, authorization: Option<&str>) -> Result<Reply> {
    if host(url)? != "huggingface.co" {
        return Err("unexpected API origin".into());
    }
    if authorization.is_some() && !url.starts_with("https://huggingface.co/api/models/") {
        return Err("credentials are limited to model metadata".into());
    }
    let mut e = connection(url)?;
    e.timeout(Duration::from_secs(45))?;
    e.follow_location(false)?;
    if let Some(value) = authorization {
        let mut headers = List::new();
        headers.append(value)?;
        e.http_headers(headers)?;
    }
    let mut body = vec![];
    let mut limits = String::new();
    let mut next = None;
    {
        let mut t = e.transfer();
        t.header_function(|line| {
            for key in ["RateLimit", "Retry-After"] {
                if let Some(v) = header(line, key)
                    && (authorization.is_none() || v.parse::<u64>().is_ok())
                {
                    limits.push_str(&format!(" {key} {v:?}"));
                }
            }
            if let Some(v) = header(line, "Link") {
                for item in v.split(',') {
                    if item.contains("rel=\"next\"")
                        && let Some((path, _)) = item
                            .trim()
                            .strip_prefix("<https://huggingface.co/api/models?")
                            .and_then(|p| p.split_once('>'))
                    {
                        next = Some(path.to_owned())
                    }
                }
            }
            true
        })?;
        t.write_function(|chunk| {
            if body.len() + chunk.len() > 16 * 1024 * 1024 {
                return Ok(0);
            }
            body.extend_from_slice(chunk);
            Ok(chunk.len())
        })?;
        t.perform()
            .map_err(|e| metadata_error(e, "Hub metadata unavailable or over 16 MiB"))?;
    }
    match e.response_code()? {
        200 => Ok(Reply::Body(body, next)),
        429 => Err(format!("RATE_LIMITED 429{limits}").into()),
        401 | 403 | 404 => Ok(Reply::Denied),
        n => Err(format!("Hub HTTP {n}").into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_errors_distinguish_certificate_failures_without_exposing_details() {
        let mut bad_file = curl::Error::new(77);
        bad_file.set_extra("private path".into());
        assert_eq!(
            metadata_error(bad_file, "unavailable"),
            "Could not load CA certificates. Check that the system CA bundle is installed and readable."
        );
        let mut untrusted = curl::Error::new(60);
        untrusted.set_extra("private hostname".into());
        assert_eq!(
            metadata_error(untrusted, "unavailable"),
            "Could not verify the server certificate."
        );
        for code in [23, 28] {
            assert_eq!(
                metadata_error(curl::Error::new(code), "unavailable"),
                "unavailable"
            );
        }
    }

    #[test]
    fn credentials_never_leave_direct_model_metadata() {
        let auth = Some("Authorization: Bearer hf_x");
        for (url, expected) in [
            (
                "https://huggingface.co/api/models?search=a",
                "credentials are limited to model metadata",
            ),
            (
                "https://huggingface.co/a/b/raw/main/LICENSE",
                "credentials are limited to model metadata",
            ),
            (
                "https://us.aws.cdn.hf.co/api/models/a/b",
                "unexpected API origin",
            ),
        ] {
            assert_eq!(get(url, auth).err().unwrap().to_string(), expected);
        }
    }

    #[test]
    fn only_public_https() {
        for s in [
            "http://example.org",
            "https://a@b.example/x",
            "https://localhost/x",
            "https://127.0.0.1/x",
            "https://a.b:123/",
            "https://a.b\\@x.y/z",
        ] {
            assert!(host(s).is_err())
        }
        for s in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.1.2",
        ] {
            assert!(!public(s.parse().unwrap()))
        }
    }
}
