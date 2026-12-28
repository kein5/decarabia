# ASTAROT catalog check

This offline check projects the single `silero-vad-v62` entry into Decarabia's package, variant and artifact fields. It reads a local Git commit, including the catalog version from `native/ops/src/downloads/catalog.rs`. It compiles the data-only model catalog and runs the exporter in a temporary directory. Use only a trusted, reviewed commit. The working tree is never used as input.

With Python 3.11+, Git and Rust from the repository toolchain, run from the Decarabia root:

```sh
python3 tools/astarot/check.py /path/to/astarot 4f64636d337372ec41eb1d6290cd667ea6724fe3
cargo test --locked --test astarot
```

Success prints TOML. A change to the reviewed values prints a diff on stderr and exits with status 1. Missing entries, multiple artifacts, remote overrides and unexpected roles also stop conversion. Review the upstream change before editing [the baseline](reviewed.toml). The fixed Hub revision, size and SHA-256 identify the F32 GGUF file. The adjacent JSON file is outside this entry. The ONNX model from the CLI example has different bytes.

The projection records the notice key and license references for review. It grants no consent. The package version, runtime requirements, verified terms text and redistribution decision are intentionally absent. The schema test fills missing fields in memory from a synthetic fixture only. No model download, lock, CAS registration or settings update occurs.
