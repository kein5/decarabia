import ael
import ael.impl
import ael.ref

ael.Requirement("manifest_v1") {
    title = "Frozen package manifest v1"
    statement = "Accept one UTF-8 TOML document per package version under the closed field set in docs/proposal.md section 7. Reject invalid input before recording any release."
    description = "The freeze covers package manifests only. Project requests and lockfiles have separate formats. V1 has no trust, signature, install hook or command fields and does not infer shard or external data references."
}
impl.Bind(ref.requirement("manifest_v1")) {
    verified_by = [
        impl.symbol("pin_measured_hub_examples_together", file = "tests/catalog_examples.rs", purpose = "Pins the published v1 examples.")
        impl.file("tests/test_manifest_schema.py", purpose = "Checks parsed examples and field mutations against the JSON Schema.")
    ]
}

ael.Component("catalog") {
    title = "Manifest validation and pinning"
    statement = "ManifestPins validates the original TOML and checks the whole batch before committing its digests."
    satisfies = [ref.requirement("manifest_v1")]
    preserves = [ref.invariant("closed_fields"), ref.invariant("sources"), ref.invariant("metadata"), ref.invariant("release_identity")]
    uses = [ref.component("artifact_formats")]
}
impl.Bind(ref.component("catalog")) {
    owns = [impl.glob("src/catalog.rs"), impl.glob("src/catalog/schema.rs"), impl.glob("schemas/manifest-v1.schema.json")]
    code = [
        impl.file("schemas/manifest-v1.schema.json")
        impl.symbol("ManifestPins::parse", file = "src/catalog.rs")
        impl.symbol("ManifestPins::pin_batch", file = "src/catalog.rs")
        impl.symbol("validate_fields", file = "src/catalog/schema.rs")
        impl.symbol("source", file = "src/catalog/schema.rs")
        impl.symbol("artifact", file = "src/catalog/schema.rs")
    ]
}

ael.Invariant("closed_fields") {
    title = "Closed tables at every level"
    scope = [ref.component("catalog")]
    statement = "Require integer schema_version 1, package, license and nonempty variants. Reject missing required keys and unknown keys in every table, including source and file license."
    description = "Use runtime and runtime_version, never runtimes or package.description. Each dependency names a variant. Each variant needs weights. JSON Schema checks parsed data and cannot distinguish TOML 1 from 1.0."
}
impl.Bind(ref.invariant("closed_fields")) {
    verified_by = [
        impl.symbol("invalid_input_does_not_claim_the_release", file = "tests/catalog.rs", purpose = "Rejects malformed input before recording a digest.")
        impl.symbol("unexpected_fields_never_claim_a_release", file = "tests/catalog.rs", purpose = "Rejects undeclared keys.")
        impl.symbol("missing_fields_never_claim_a_release", file = "tests/catalog.rs", purpose = "Checks required fields.")
        impl.symbol("validates_nested_tables_and_source_specific_fields", file = "tests/catalog.rs", purpose = "Checks nested and provider-specific keys.")
        impl.symbol("each_variant_needs_weights_and_can_have_multiple_shards", file = "tests/catalog_paths.rs", purpose = "Requires weights while allowing shards.")
    ]
}

ael.Invariant("sources") {
    title = "Provider identity"
    scope = [ref.component("catalog")]
    statement = "Artifact and license URLs require HTTPS and a host without userinfo. Allow bracketed IPv6, an empty port or a decimal port from 0 through 65535, and @ outside the authority. Hub requires a bare or namespaced repo, a 40-digit hexadecimal commit and a relative file. GitHub releases require owner/repo, a tag and a single asset name."
    description = "Within a manifest the same Hub repo/commit/file or GitHub repo/tag/asset must have one digest. Compare Hub commit IDs and GitHub repositories without regard to ASCII case. Preserve the original spelling in the pinned bytes. If an artifact declares sha256_origin, accept only source-guaranteed, source-api, hub-api or first-download. Treat hub-api as an alias for source-api."
}
impl.Bind(ref.invariant("sources")) {
    verified_by = [
        impl.symbol("https_sources_require_an_absolute_https_location_without_userinfo", file = "tests/catalog_https.rs", purpose = "Checks URL authority and scheme.")
        impl.symbol("rejects_mutable_or_malformed_revisions_even_on_later_artifacts", file = "tests/catalog_hub.rs", purpose = "Requires full commit IDs throughout.")
        impl.symbol("rejects_malformed_repository_ids_on_later_artifacts", file = "tests/catalog_hub.rs", purpose = "Checks Hub repository syntax.")
        impl.symbol("checks_destination_and_hub_file_names_before_pinning", file = "tests/catalog_paths.rs", purpose = "Checks relative paths.")
        impl.symbol("rejects_malformed_github_repo_tag_and_asset", file = "tests/catalog_github.rs", purpose = "Checks release coordinates.")
        impl.symbol("one_hub_file_at_one_commit_cannot_have_two_digests", file = "tests/catalog_hub.rs", purpose = "Rejects conflicting Hub digests.")
        impl.symbol("one_github_release_asset_cannot_have_two_digests", file = "tests/catalog_github.rs", purpose = "Rejects conflicting release digests.")
        impl.symbol("https_sources_allow_ports_and_at_signs_outside_the_authority", file = "tests/catalog_https.rs", purpose = "Checks IPv6, port boundaries and @ in paths and queries.")
        impl.symbol("package_and_file_license_urls_require_https_without_userinfo", file = "tests/catalog_https.rs", purpose = "Checks both license scopes.")
        impl.symbol("accepts_bare_and_namespaced_hub_repository_ids", file = "tests/catalog_hub.rs", purpose = "Checks both repository forms and the segment length limit.")
        impl.symbol("accepts_full_hex_revisions_and_keeps_the_original_spelling_pinned", file = "tests/catalog_hub.rs", purpose = "Distinguishes revision comparison from byte identity.")
        impl.symbol("variants_can_share_a_pinned_hub_file_only_with_the_same_digest", file = "tests/catalog_hub.rs", purpose = "Allows variants to share a file with a matching digest.")
        impl.symbol("accepts_valid_github_release_source_and_three_tier_provenance", file = "tests/catalog_github.rs", purpose = "Checks release coordinates, supported digest origins, the hub-api alias and rejection of etag.")
        impl.symbol("blank_source_locations_never_claim_a_release", file = "tests/catalog.rs", purpose = "Rejects blank Hub repositories and HTTPS locations before pinning.")
    ]
}

ael.Invariant("metadata") {
    title = "Artifact and license values"
    scope = [ref.component("catalog")]
    statement = "File and license SHA-256 values use 64 lowercase hexadecimal digits. File sizes are positive integers, memory estimates are nonnegative integers and redistribution is allowed, denied or unknown."
}
impl.Bind(ref.invariant("metadata")) {
    verified_by = [
        impl.symbol("validates_every_artifact_and_license_digest_before_pinning", file = "tests/catalog_integrity.rs", purpose = "Checks both digest fields.")
        impl.symbol("artifact_size_must_be_a_positive_integer", file = "tests/catalog_integrity.rs", purpose = "Excludes zero bytes.")
        impl.symbol("memory_estimates_must_be_nonnegative_integers", file = "tests/catalog_integrity.rs", purpose = "Allows zero MiB.")
        impl.symbol("only_explicit_redistribution_values_can_be_pinned", file = "tests/catalog_redistribution.rs", purpose = "Rejects other declarations.")
    ]
}

ael.Invariant("release_identity") {
    title = "Atomic release pins"
    scope = [ref.component("catalog")]
    statement = "A package ID and version bind the SHA-256 of the original bytes, including comments and newlines. Malformed or conflicting batches leave existing pins unchanged and add no pins."
}
impl.Bind(ref.invariant("release_identity")) {
    verified_by = [
        impl.symbol("pins_original_bytes_even_when_parsed_toml_is_identical", file = "tests/catalog.rs", purpose = "Distinguishes byte changes from parsed equality.")
        impl.symbol("malformed_manifest_leaves_earlier_releases_unpinned", file = "tests/catalog.rs", purpose = "Checks rollback on invalid input.")
        impl.symbol("pin_batch_rejects_conflicts_within_the_batch_or_with_existing_pins", file = "tests/catalog.rs", purpose = "Checks both conflict paths.")
    ]
}

ael.Component("artifact_formats") {
    title = "Artifact format policy"
    statement = "Check every variant declaration, destination and source name before pinning. Names do not establish file contents."
    satisfies = [ref.requirement("manifest_v1")]
    preserves = [ref.invariant("pickle_rejection"), ref.invariant("bin_permission")]
}
impl.Bind(ref.component("artifact_formats")) {
    owns = [impl.glob("src/catalog/pickle.rs")]
    code = [impl.symbol("reject_unapproved"), impl.symbol("blocked_url"), impl.symbol("uncompressed")]
}

ael.Invariant("pickle_rejection") {
    title = "No declaration permits a pickle extension"
    category = "security"
    scope = [ref.component("artifact_formats")]
    statement = "Reject pt, pth, ckpt, pkl and pickle regardless of declared format, ignoring ASCII case. Reject these formats themselves even with harmless names."
    description = "Check the final extension after stripping recognized compression suffixes from destinations, Hub files, release assets and HTTPS names. Decode the last URL segment once after removing query and fragment."
}
impl.Bind(ref.invariant("pickle_rejection")) {
    verified_by = [
        impl.symbol("data_formats_never_allow_pickle_names", file = "tests/catalog_bin.rs", purpose = "Crosses all three bin permissions with all five pickle extensions.")
        impl.symbol("rejects_declared_pickle_formats_even_with_onnx_filenames", file = "tests/catalog_integrity.rs", purpose = "Checks the declaration independently.")
        impl.symbol("compression_does_not_hide_a_pickle_name", file = "tests/catalog_pickle.rs", purpose = "Checks wrapped names.")
        impl.symbol("compression_does_not_hide_an_escaped_pickle_url", file = "tests/catalog_pickle.rs", purpose = "Checks percent escapes under compression.")
        impl.symbol("rejects_pickle_hub_files_even_with_an_onnx_destination", file = "tests/catalog_paths.rs", purpose = "Checks the upstream filename independently.")
        impl.symbol("pickle_extensions_before_another_format_do_not_block_a_name", file = "tests/catalog_paths.rs", purpose = "Keeps internal extensions distinct from final ones.")
    ]
}

ael.Invariant("bin_permission") {
    title = "Variant-local bin permission"
    scope = [ref.component("artifact_formats")]
    statement = "Reject bin as a format. Allow a bin extension only for the same variant's ONNX, GGUF or safetensors declaration."
}
impl.Bind(ref.invariant("bin_permission")) {
    verified_by = [
        impl.symbol("bin_requires_a_recognized_weight_format", file = "tests/catalog_bin.rs", purpose = "Checks the allowlist.")
        impl.symbol("a_safe_declaration_only_applies_to_its_own_variant", file = "tests/catalog_bin.rs", purpose = "Prevents permission leaking across variants.")
        impl.symbol("compressed_bin_names_follow_the_bin_rule", file = "tests/catalog_pickle.rs", purpose = "Checks wrapped bin names.")
    ]
}
