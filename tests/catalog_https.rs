use decarabia::catalog::{ManifestPins, PinError};

const LOGMEL: &str = include_str!("fixtures/demo/catalog/logmel.toml");

fn manifest(url: &str) -> String {
    LOGMEL.replace("https://example.org/logmel/1.0.3/frontend.onnx", url)
}

#[test]
fn https_sources_require_an_absolute_https_location_without_userinfo() {
    for url in [
        "http://example.org/model",
        "file:///model",
        "//example.org/model",
        "https://",
        "https:///model",
        "https://?model",
        "https://:443/model",
        "https://example.org:65536/model",
        "https://example.org:+443/model",
        "https://example.org:abc/model",
        "https://example.org:443:80/model",
        "https://[2001:db8::1]:65536/model",
        "https://[2001:db8::1]443/model",
        "https://[bad]:443/model",
        "https://example.org]:443/model",
        "https://[2001:db8::1/model",
        "https://2001:db8::1/model",
        "https://user@example.org/model",
        "https://user:pass@example.org/model",
        "https://example.org bad/model",
        "https://example.org\\\\model",
    ] {
        let mut pins = ManifestPins::default();
        assert_eq!(
            pins.pin(manifest(url).as_bytes()),
            Err(PinError::InvalidField {
                section: "source",
                field: "url".into(),
            }),
            "{url:?}"
        );
        assert!(pins.pin(LOGMEL.as_bytes()).is_ok());
    }
}

#[test]
fn https_sources_allow_ports_and_at_signs_outside_the_authority() {
    for url in [
        "HtTpS://example.org:443/@models/file",
        "https://example.org?name=a@b",
        "https://[2001:db8::1]/model",
        "https://[2001:db8::1]:8443/model",
        "https://example.org:0/model",
        "https://example.org:/model",
        "https://example.org:65535/model:abc?port=:65536",
    ] {
        assert!(
            ManifestPins::default()
                .pin(manifest(url).as_bytes())
                .is_ok()
        );
    }
}

#[test]
fn package_and_file_license_urls_require_https_without_userinfo() {
    let (_, rest) = LOGMEL.split_once("[license]").unwrap();
    let (license, _) = rest.split_once("[[variants]]").unwrap();
    for url in [
        "http://example.org/LICENSE",
        "https://user@example.org/LICENSE",
        "LICENSE",
    ] {
        let invalid = license.replace("https://example.org/logmel/LICENSE", url);
        for input in [
            LOGMEL.replace(license, &invalid),
            format!("{LOGMEL}\n[variants.artifacts.license]{invalid}"),
        ] {
            let mut pins = ManifestPins::default();
            assert_eq!(
                pins.pin(input.as_bytes()),
                Err(PinError::InvalidField {
                    section: "license",
                    field: "url".into(),
                })
            );
            assert!(pins.pin(LOGMEL.as_bytes()).is_ok());
        }
    }
}
