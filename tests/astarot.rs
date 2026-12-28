use decarabia::catalog::ManifestPins;
use toml::Table;

const REVIEW: &str = include_str!("../tools/astarot/reviewed.toml");

#[test]
fn static_catalog_review_is_not_an_installable_manifest() {
    assert!(ManifestPins::default().pin(REVIEW.as_bytes()).is_err());
}

#[test]
fn silero_projection_fits_the_manifest_schema() {
    let mut review = REVIEW.parse::<Table>().unwrap();
    let mut fixture = include_str!("fixtures/demo/catalog/logmel.toml")
        .parse::<Table>()
        .unwrap();
    // Only the fixture supplies version, runtime requirements and license text.
    let package = fixture["package"].as_table_mut().unwrap();
    package.extend(
        review
            .remove("package")
            .unwrap()
            .as_table()
            .unwrap()
            .clone(),
    );
    let variant = fixture["variants"].as_array_mut().unwrap()[0]
        .as_table_mut()
        .unwrap();
    let [selected] = review["variants"].as_array().unwrap().as_slice() else {
        panic!("expected a single VAD variant")
    };
    variant.extend(selected.as_table().unwrap().clone());
    let [model] = variant["artifacts"].as_array().unwrap().as_slice() else {
        panic!("expected only the reviewed GGUF file")
    };
    assert_eq!(model["path"], model["source"]["file"]);
    assert_eq!(model["role"].as_str(), Some("weights"));
    assert_eq!(model["size"].as_integer(), Some(1_238_624));
    let manifest = toml::to_string(&fixture).unwrap();
    ManifestPins::default().pin(manifest.as_bytes()).unwrap();
}

#[path = "../tools/astarot/quote.rs"]
mod quote;

#[test]
fn catalog_strings_roundtrip_as_toml() {
    let name = "O'Brien \"F32\" \\ · \n\u{1}\u{7f}";
    let document = format!("name = {}", quote::quoted(name));
    assert_eq!(
        document.parse::<Table>().unwrap()["name"].as_str(),
        Some(name)
    );
}
