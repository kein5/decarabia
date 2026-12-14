# Decarabia

Decarabia is a package manager for managing the AI models you use on your PC in one place. **Implementation has started. Model management commands are not available yet.**

For example, when you want to use a speech recognition model on another PC, copying only the weights can leave you missing dictionaries or with configuration files whose versions do not match. With Decarabia, you decide once on the combination of required files and auxiliary models, and record their sources, versions, sizes, and hashes. On another PC, you can use that record to verify that exactly the same content is in place.

## Try the current implementation

The Rust library validates package and variant IDs through `decarabia::manifest::{PackageId, VariantId}`. The `modelhub` CLI currently supports only `--help` and `--version`. With a Rust toolchain supporting edition 2024, run:

```sh
cargo build --locked
cargo test --locked
cargo run --locked --bin modelhub -- --help
```

## Intended usage

1. **Choose** — Search for the model you want to use, and check its compatibility with your runtime environment, the download size, the free space required, and the terms of use, including those of dependent models.
2. **Fetch** — Agree to the required terms, then fetch the model. If the connection drops, the download can resume from where it stopped, provided the source supports it.
3. **Reuse** — When another app belonging to the same user needs the same files, reuse the verified stored data. Note that making a copy for an app may require additional space.
4. **Maintain** — Check for missing or corrupted files and repair only what is needed. Removing a model from one app leaves the data used by other apps in place.

We are building a standalone CLI (`modelhub`) and a Rust library for Linux and Windows. The first integration target is ASTAROT. Other apps can use it too, and inference is handled by each app's own engine.

The [initial proposal](docs/proposal.md) describes the intended scope, and the [v0.1 design](docs/design.md) covers concrete examples, behavior when failures occur, and design decisions.

The [MIT License](LICENSE) covers the Decarabia software itself. Models, related files, and external libraries are each subject to their own terms of use.
