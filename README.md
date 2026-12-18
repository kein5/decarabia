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
  <a href="#offline-demo">Offline demo</a> ·
  <a href="docs/proposal.md">Proposal</a> ·
  <a href="docs/design.md">version plan</a> ·
  <a href="LICENSE">MIT license</a>
</p>

<p align="center">
  <img src="https://github.com/kein5/decarabia/actions/workflows/rust.yml/badge.svg?branch=main" alt="Rust CI on main">
  <img src="https://img.shields.io/badge/license-MIT-E3B341" alt="MIT license">
</p>

> [!IMPORTANT]
> The 0.1.0 CLI works offline. It does not fetch model files or license texts from the network. Supply a trusted local catalog, license texts, and model files. Downloads and recovery are planned for a later version.

Copy a speech recognition model's weights to another PC and you may find that a dictionary is missing or a configuration file belongs to a different version.

The idea behind Decarabia is to describe a working setup once in a package manifest. It lists the required files and auxiliary models along with their sources, versions, sizes, and hashes. On the second PC, you can use that record to check that the contents match exactly.

## Build and test

Use the Rust version in [mise.toml](mise.toml) and a C compiler for bundled SQLite. From the repository root, build the project and run the library and CLI tests.

```sh
cargo build --locked
cargo test --locked
cargo run --locked --bin decarabia -- --help
cargo run --locked --bin decarabia -- --version
```

## Offline demo

Run these commands in a Bash shell at the repository root on x86-64 Linux. The demo uses synthetic files. The runtime arguments describe the target. The CLI does not start an inference engine.

```sh
export PATH="$PWD/target/debug:$PATH"
demo="$PWD/tests/fixtures/demo"
work=$(mktemp -d)
export DECARABIA_HOME="$work/store"
cd "$work"
cat > decarabia.toml <<'TOML'
schema_version = 1
[project]
id = "voice"
[[requirements]]
id = "demo/ja-asr"
version = "^1"
variant = "onnx-cpu"
TOML
decarabia resolve decarabia.toml "$demo" decarabia.lock onnxruntime 1.18.0 onnx
```

Check the two selected versions and both license texts. The empty store estimate includes 71 bytes for blobs, 71 for copies, and a 64 MiB reserve. If you accept every required item, paste the lock digest printed by `resolve` at the prompt.

```sh
read -r -p 'Lock SHA-256: ' digest
decarabia import decarabia.toml "$demo" decarabia.lock "$demo/import" --accept "$digest"
decarabia list
decarabia path demo/ja-asr
decarabia verify demo/ja-asr
```

Expect two packages in the same generation and three verified files. To reproduce the setup on another PC with the same target, copy the project, lock, and demo directory unchanged. Run the import there with your own approval. Use a private local store on one filesystem.

For your own bundle, put one manifest per release in `catalog/NAME.toml`. Put the package license in `terms/NAME.txt` or `terms/SHA256.txt`. File licenses use `terms/SHA256.txt`. Put each artifact under `SOURCE/NAME/` at its manifest path. The lock includes the whole catalog snapshot. Use a new lock filename when inputs change.

`import` creates a generation and updates the current path for each selected package. Before staging files it checks the available space on the store filesystem. It counts missing unique blobs, every new view copy and a 64 MiB margin. Only verified blobs count toward reuse. This check does not reserve space. A concurrent writer can still exhaust the disk. The store directory and database may already exist after a failed import.

Failures opening or initializing the database and insufficient space (`NO_SPACE`) return exit code 4. Check the reported path and write permissions. On Windows, choose a shorter absolute `DECARABIA_HOME` if a path exceeds the filesystem limit. Use the same store for subsequent commands. Invalid arguments return 2, missing or incorrect approval returns 3, and content verification failures return 5.

`verify` checks every view file and blob in the named package's generation. Keep older paths if you need the original group of packages after another import.

## Rust library

| Module | What you can do today |
| --- | --- |
| [`decarabia::offline`](src/offline.rs) | Resolve a bundle, import a generation, list packages, locate a view, and verify its contents. |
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

The [initial proposal](docs/proposal.md) explains the scope of the project. The [version plan](docs/design.md) includes examples, failure handling, and the reasons behind the design decisions.

## License

The [MIT License](LICENSE) covers Decarabia itself. See the [third-party notices](THIRD-PARTY-NOTICES.txt) and [Rust standard library notices](COPYRIGHT-library.html) for external libraries. Models and related files have their own terms.
