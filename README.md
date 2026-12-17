<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-horizontal-dark.png">
    <img src="docs/brand/logo-horizontal-light.png" width="600" alt="Decarabia">
  </picture>
</h1>

<p align="center">
  A package manager for local AI models, in development for Linux and Windows
</p>

<p align="center">
  <a href="#build-and-test">Build and test</a> ·
  <a href="#rust-library">Rust library</a> ·
  <a href="#planned-workflow">Planned workflow</a> ·
  <a href="docs/proposal.md">Proposal</a> ·
  <a href="docs/design.md">v0.1 design</a> ·
  <a href="LICENSE">MIT license</a>
</p>

<p align="center">
  <img src="https://github.com/kein5/decarabia/actions/workflows/rust.yml/badge.svg?branch=main" alt="Rust CI on main">
  <img src="https://img.shields.io/badge/license-MIT-E3B341" alt="MIT license">
</p>

> [!IMPORTANT]
> The standalone `deca` CLI supports only `--help` and `--version`. Model management commands are not available yet.

Copy a speech recognition model's weights to another PC and you may find that a dictionary is missing or a configuration file belongs to a different version.

The idea behind Decarabia is to describe a working setup once in a package manifest. It lists the required files and auxiliary models along with their sources, versions, sizes, and hashes. On the second PC, you can use that record to check that the contents match exactly.

## Build and test

Use a Rust toolchain that supports the 2024 edition. From the repository root, build the project and run the library and CLI tests.

```sh
cargo build --locked
cargo test --locked
cargo run --locked --bin deca -- --help
cargo run --locked --bin deca -- --version
```

## Rust library

| Module | What you can do today |
| --- | --- |
| [`decarabia::manifest`](src/manifest.rs) | Validate package and variant IDs, stable package versions, and individual relative file names. Look up files by role. |
| [`decarabia::catalog`](src/catalog.rs) | Keep in-memory pins for manifest bytes and detect changes to the same package ID and version. Compute a catalog snapshot ID from relative paths and manifest hashes. |
| [`decarabia::resolve`](src/resolve.rs) | Read [project requirements](src/resolve/project.rs) and hash the original TOML bytes. Select the highest release that meets the supplied constraints. Trace cycles and missing dependencies back to a requested root. |
| [`decarabia::platform`](src/platform.rs) | Check OS and CPU architecture requirements for selected packages and their dependencies. See which requirements fail or lack detection data. |
| [`decarabia::integrity`](src/integrity.rs) | Use `Sha256Digest` to check a byte stream against a pinned SHA-256 digest and a positive file size. |
| [`decarabia::repair`](src/repair.rs) | Plan repairs using verified local copies. If none are available offline, identify the missing digest. |
| [`decarabia::store`](src/store.rs) | Call `root()` to locate the per-user store without creating it. Compute paths for blobs, license text, and manifests in a catalog snapshot. |
| [`decarabia::capacity`](src/capacity.rs) | Estimate the bytes left to download after a restart or resume. Calculate disk space separately for missing files, app copies, and a reserve. |
| [`decarabia::resume`](src/resume.rs) | Decide whether to restart a download, resume from a checkpoint, or verify the file on disk. |
| [`decarabia::terms`](src/terms.rs) | Find missing approvals for a plan by matching the user, release, variant, scope, and license terms. |

## Planned workflow

1. **Choose a model.** Search for a model that works with your runtime. Check the download size, required disk space, and terms of use for the model and its dependencies.
2. **Fetch the files.** Accept the required terms and start the download. If the source supports resumable downloads, you can pick up where you left off after a dropped connection.
3. **Reuse verified files.** Apps running under the same user account can share files in the store. An app that needs its own copy may require extra disk space.
4. **Repair or remove a model.** Check for missing or corrupt files and repair only those files. Removing a model from one app leaves files used by other apps in place.

ASTAROT is the first planned integration. Other apps can use the Rust library too. Each app runs inference with its own engine.

The [initial proposal](docs/proposal.md) explains the scope of the project. The [v0.1 design](docs/design.md) includes examples, failure handling, and the reasons behind the design decisions.

## License

The [MIT License](LICENSE) covers Decarabia itself. Models, related files, and external libraries each have their own terms.
