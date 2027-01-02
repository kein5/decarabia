[package]
name = "decarabia"
edition = "v0.13.3"
version = "0.1.0"

[dependencies]
ael = { path = ".gen/ael" }
packs = { path = ".gen/packs" }

[ael]
# Repository-relative globs excluded from source indexing.
# This first contract covers catalog ingestion. Keep tests indexed for verified_by.
ignore = [
    "target/**", "tools/**", "src/bin/**", "src/lib.rs",
    "src/capacity.rs", "src/draft.rs", "src/github.rs", "src/hub.rs", "src/hub/**",
    "src/integrity.rs", "src/manifest.rs", "src/manifest/**",
    "src/offline.rs", "src/offline/**", "src/platform.rs", "src/repair.rs",
    "src/resolve.rs", "src/resolve/**", "src/resume.rs", "src/store.rs",
    "src/store/**", "src/terms.rs",
]
