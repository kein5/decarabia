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
  <a href="#try-a-hub-model">Try a Hub model</a> ·
  <a href="docs/proposal.md">Proposal</a> ·
  <a href="docs/design.md">version plan</a> ·
  <a href="LICENSE">MIT license</a>
</p>

<p align="center">
  <img src="https://github.com/kein5/decarabia/actions/workflows/rust.yml/badge.svg?branch=main" alt="Rust CI on main">
  <img src="https://img.shields.io/badge/license-MIT-E3B341" alt="MIT license">
</p>

> [!IMPORTANT]
> The 0.1.0 CLI works offline. The Linux and Windows archives for 0.2.0 include `hub`. Linux requires the system libcurl.so.4 and a CA certificate bundle for HTTPS. Source builds still need `--features hub` for online commands.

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

## Try a Hub model

The optional `hub` feature adds synchronous HTTPS through libcurl. On Linux, install the development packages for libcurl, OpenSSL and pkg-config. On Windows, use the MSVC C++ build tools and Windows SDK. The example uses a public voice activity detector. No Hub token is needed. The CLI checks files and does not run inference.

### Linux x86-64

On minimal Ubuntu 22.04 images, install `ca-certificates` alongside `libcurl4`. If `decarabia info` reports `Could not load CA certificates`, check that the system CA bundle is present and readable at `/etc/ssl/certs/ca-certificates.crt`.

On AlmaLinux 9.9, a CLI built on Ubuntu 22.04 can print `no version information available` for `libcurl.so.4` even when `decarabia info` succeeds. Check the exit status and any other messages on stderr. If you see `Could not load CA certificates`, check that you can read `/etc/pki/tls/certs/ca-bundle.crt` and its symlink target.

Run in Bash at the repository root. Use a new private directory on a local filesystem.

```bash
cargo build --locked --features hub
cargo test --locked --features hub
bin="$PWD/target/debug/decarabia"
work=$(mktemp -d)
export DECARABIA_HOME="$work/store"
ref=onnx-community/silero-vad@e71cae966052b992a7eca6b17738916ce0eca4ec
"$bin" search silero-vad --task voice-activity-detection --license mit
"$bin" info "$ref"
plan=(install "$ref" "$work/bundle" local/silero-vad 1.0.0 onnxruntime 1.18.0 onnx --file onnx/model_int8.onnx=weights)
"$bin" "${plan[@]}"
```

Review the MIT text, source, runtime assumptions, files and total size. The runtime arguments describe your target. The Hub cannot certify compatibility or identify every dependency. Stop here to decline. If you approve the plan, paste only its 64-character review hash.

```bash
read -r -p 'Review hash: ' approval
"$bin" "${plan[@]}" --accept "$approval"
"$bin" tag add local/silero-vad voice
"$bin" list --task voice-activity-detection --tag voice --hub-tag license:mit
"$bin" verify local/silero-vad
sha256sum "$("$bin" path local/silero-vad)/onnx/model_int8.onnx"
"$bin" doctor
```

### Windows x86-64 acceptance procedure

The NTFS recheck passed on `ebae79f` in [#128](https://github.com/kein5/decarabia/pull/128). The [ReFS checks](docs/0.2.0-review.md#実機と仮想ディスクでの転送) covered a real model transfer on physical Windows hardware and synthetic data on a virtual disk in CI. Use PowerShell from the repository root in a new session.

```powershell
cargo build --locked --features hub
cargo test --locked --features hub
$bin = (Resolve-Path .\target\debug\decarabia.exe).Path
$work = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
$env:DECARABIA_HOME = Join-Path $work store
$ref = 'onnx-community/silero-vad@e71cae966052b992a7eca6b17738916ce0eca4ec'
& $bin search silero-vad --task voice-activity-detection --license mit
& $bin info $ref
$plan = @('install', $ref, (Join-Path $work bundle), 'local/silero-vad', '1.0.0', 'onnxruntime', '1.18.0', 'onnx', '--file', 'onnx/model_int8.onnx=weights')
& $bin @plan
```

Review the printed terms and selection. Continue only if you approve.

```powershell
$approval = Read-Host 'Review hash'
& $bin @plan --accept $approval
& $bin tag add local/silero-vad voice
& $bin list --task voice-activity-detection --tag voice --hub-tag license:mit
& $bin verify local/silero-vad
$view = & $bin path local/silero-vad
Get-FileHash -Algorithm SHA256 (Join-Path $view 'onnx\model_int8.onnx')
& $bin doctor
```

### What to check on both systems

- Search returns `onnx-community/silero-vad`. The pinned inventory offers several ONNX files. Omitting the selection must stop the install. Preview must create no model files.
- The approved plan downloads the selected 639,383-byte file. Its SHA-256 is `90b026c95f054d59d7bf79387b0ed93c8950f35a4d8b741cd78d4bb23a7d2776`. The generated `bundle/decarabia.lock` records `hub-api`. A file without an upstream SHA-256 gets `first-download` and a digest computed after approval.
- The filtered list contains one registration, verify reports one file, and doctor reports `ok`. A different personal tag should yield no rows. Record the OS, commit, command results and file hash. Never include tokens or signed redirects.

Use `--file path=skip` to exclude a suggested companion and `--file path=role` to assign a role. Unsupported formats, including pickle candidates, cannot be enabled by assigning a role. When terms are unknown the CLI requires a second, separate `--accept-unknown` with the same review hash. Acknowledging uncertainty grants no rights. Gated downloads require approval on the Hub and an existing `HF_TOKEN` environment variable. Direct connections require a public IPv4 address.

For a private Hugging Face model, set `HF_TOKEN` in the process environment with read access and pass the repository ID directly to `info` or `install`. Search stays anonymous. If the anonymous metadata request returns 401, 403 or 404, the CLI retries it once with the token on huggingface.co. The preview shows `private=true`. Review the terms yourself. Private installs require both approval flags, even when the model card names a license. Keep the bundle, store and terminal output private because they identify the repository. Never put a token on the command line.

Keep the generated bundle. Repeat the approved command after interruption. To reproduce an existing lock, use `decarabia sync PROJECT BUNDLE LOCK --accept LOCK_SHA256` with the final lock hash. Review the original terms first. The lock hash differs from the review hash. A trusted local bundle may also declare fixed HTTPS files. The transport accepts simple HTTPS origins without URL credentials, explicit ports or query parameters. For Hub downloads, redirects outside the source origin are restricted to supported Hub delivery hosts.

## Manage local files

`decarabia list` accepts repeated filters. Values on one axis are alternatives. Different axes must all match. Use `--task`, `--language`, `--tag` and `--hub-tag` to distinguish the namespaces. Personal tags survive upgrades and reinstallation. Delete one with `decarabia tag remove PACKAGE TAG`.

If a model installed with v0.1.0 is missing from a filtered list, run `decarabia list` without filters. Upgrading the store does not populate language or task labels for existing installations. To find a model without importing it again, copy its package ID from the first column and substitute it for `PACKAGE` in `decarabia tag add PACKAGE voice`. Then run `decarabia list --tag voice`. Personal tags only match `--tag`.

`decarabia remove PACKAGE --project OWNER` unregisters a root. The project argument is optional if only one owner exists. Registrations carried over from v0.1.0 use the owner `legacy`.

If `remove` reports `failed to write to stdout`, it may already have removed the registration. The same applies when the reader closes the pipe before `remove` can write the result. In that case, `remove` exits with status 1 without printing the error. The package can still appear in `decarabia list` because another project owns it.

**Avoid automatic retries.** If the same project has registered the package again, repeating the command removes the new registration. Confirm that you still want to remove the project's current registration before retrying. Keep the same `--project OWNER`. Omitting it can remove another project's registration instead. If the retry reports `no root registration`, stop.

Run `decarabia gc --dry-run` to inspect logical bytes, then `decarabia gc` to reclaim unreachable objects. Close applications using old paths first. Running applications do not yet hold leases.

Both GC modes stop before collection if a registered file index disagrees with its stored lock or a file in a current view is missing. The error identifies the affected generation for a missing view. Use `decarabia doctor` to check file contents and find interrupted work.

If a pending collection still has a registered view in `trash`, `gc` stops and reports the generation. Preserve the store and inspect `doctor` before recovery. For a pending blob referenced by an installed generation, GC verifies the stored copy or restores a verified copy from trash if the original is missing. If verification fails or neither copy exists, GC stops and keeps the pending record. A download checkpoint alone can precede both copies, so GC checks an available copy but allows both to be absent. A dry run estimates unreachable data only.

## Offline use

Default builds have no network dependencies. Use `decarabia resolve PROJECT BUNDLE LOCK RUNTIME VERSION FORMAT`, review the terms, then run `decarabia import PROJECT BUNDLE LOCK SOURCE --accept LOCK_SHA256`. Each user must approve the reviewed inputs independently.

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

The [v1 package manifest](docs/proposal.md#7-パッケージマニフェスト-schema-v1) describes one release. See the [examples from real Hub downloads](examples/manifests/) and the [JSON Schema](schemas/manifest-v1.schema.json) for parsed TOML. Each example covers a single file. The catalog also checks the original TOML bytes and consistency across entries.

For your own bundle, put one manifest per release in `catalog/NAME.toml`. Put the package license in `terms/NAME.txt` or `terms/SHA256.txt`. File licenses use `terms/SHA256.txt`. Put each artifact under `SOURCE/NAME/` at its manifest path. The lock includes the whole catalog snapshot. Use a new lock filename when inputs change.

A successful `import` records the SHA-256 of each selected manifest by package ID and version. The store keeps these hashes after `remove` and `gc`. If `import` reports `manifest changed`, restore the original manifest byte for byte, including line endings. For an intentional change, use a new package version and review the new lock.

`import` creates a generation and updates the current path for each selected package. Before staging files it checks the available space on the store filesystem. It counts missing unique blobs, every new view copy and a 64 MiB margin. Only verified blobs count toward reuse. This check does not reserve space. A concurrent writer can still exhaust the disk. The store directory and database may already exist after a failed import.

Failures opening or initializing the database and insufficient space (`NO_SPACE`) return exit code 4. Check the reported path and write permissions. On Windows, choose a shorter absolute `DECARABIA_HOME` if a path exceeds the filesystem limit. Use the same store for subsequent commands. Invalid arguments return 2, missing or incorrect approval returns 3, and content verification failures return 5.

On Linux, if `import` reports `NO_SPACE`, replace `STORE` with the store directory shown in the error. Run `df -h STORE` to check available space and `df -i STORE` to check free inodes. When `IFree` reaches zero, creating a file or directory can fail even with space left. Cleanup after a failed import may free some inodes. Free space or inodes on the same filesystem, then retry the original import. Keep the store files intact.

### Check an interrupted local import

`import` can register a generation before it prints the generation ID. If the process stops without printing an ID, check the same store before retrying. Each successful retry creates another generation, even with the same lock.

1. Run `decarabia list` without filters. Compare the generation IDs for the selected packages with those from before the import, if available.
2. Run `decarabia verify PACKAGE` for each selected package that appears in the list. Replace `PACKAGE` with its ID, such as `demo/ja-asr`. Compare the reported generation ID with the one in the list. The previous generation can still pass verification.
3. Read the output of `decarabia doctor` even if it exits with code 0. If the process stopped before registration, you may see `unregistered view` and `staging` for the same ID. These entries can remain after a retry and garbage collection.

## Store recovery

If `db.sqlite3` is missing or empty, initialization stops when any of `views`, `trash`, `staging`, `blobs` or `terms` contains entries.

**Check a restored store before running `gc`.** If you combine a newer database with older files, `list` can show a generation whose view is missing. Both GC modes preserve the older views in that case. A file can still be present with the wrong contents, so verify the restored store before collection.

1. Close all applications using the store and preserve the affected directory. Choose a consistent backup in which the database and files reflect the same point in time. Restore the entire store to a separate location. Set `DECARABIA_HOME` to that location.
2. Run `decarabia doctor` and read its output even if it exits with code 0. An older database paired with newer files can leave an `unregistered view` even when the registered packages pass verification.
3. Run `decarabia list` and compare the generation IDs with the ones you expect. Run `decarabia verify PACKAGE` for each listed package. If verification fails or you find unexpected generations or an unregistered view, keep the copies intact and resolve the discrepancy before using the store or running `gc`.

If you restore a registered view after an interrupted collection, restore the complete view directory. Before clearing its pending record, `gc` checks the stored lock, file index, and each view file’s size and SHA-256 digest. If a check fails, preserve the store and inspect `doctor` before retrying.

`verify` compares the file index with the stored lock, checks the stored package and file license texts against their SHA-256 digests, and checks each registered view file and blob in the named package's generation. An old path may disappear after manual collection.

### Repair a registered package

If `verify` fails or `gc` reports a missing current view, stop other writers and back up the store. Check the diagnostics, then repair the affected generation. For example, after importing the offline demo, run these commands in the same shell.

```sh
decarabia doctor
decarabia repair demo/ja-asr
decarabia verify demo/ja-asr
decarabia path demo/ja-asr
```

Repair uses the stored lock and checks the registration, manifest pins, license texts and required approvals. It works offline. It will not reconstruct a missing database, accept terms or download files. An active job, insufficient space or a storage error can stop repair with exit code 4.

For each missing or damaged blob, repair looks for a local copy that matches the pinned size and SHA-256. It can use a previous view or a copy tracked by an interrupted collection. If a required digest is unavailable, repair reports `MISSING_OFFLINE` and the digest, keeps the registrations and exits with code 5. Recover from a consistent backup or import the original files into a new store.

Repair moves damaged blobs to `trash/quarantine` for inspection, even when no replacement is available. `doctor` reports how many entries remain there. They still take up space after `gc`. Verify the repaired packages and keep a backup before removing any quarantined files yourself.

If only a blob needed repair, the current paths stay the same. If a view file was missing or damaged, repair builds a separate generation for the entire lock. It switches registrations only after verification. Other projects keep their selection priority. Check the new paths and close applications using old ones before running `gc`.

### Recover a local project after a blob verification failure

If `import` exits with code 5 and names a file under the store's `blobs` directory, retrying in that store can fail even with a valid source. After a failed import, `doctor` can report `unregistered blob` for either an intact or a damaged file.

To check an unregistered blob, stop all writers to the store. Find the artifact by package and path in your reviewed lock. If its `sha256` matches the name reported by `doctor`, locate the file under `blobs/sha256/XX/HASH` in the store. Replace `HASH` with the full digest and `XX` with its first two characters.

For a regular file, run the command for your shell. At the prompt, enter the full path on one line without surrounding quotes.

- Bash on Linux: `IFS= read -r -p 'Blob path: ' blob && sha256sum -- "$blob"`
- PowerShell: `Get-FileHash -LiteralPath (Read-Host 'Blob path') -Algorithm SHA256 | Select-Object -ExpandProperty Hash`

Compare the result with the artifact's `sha256`, ignoring letter case. A match confirms the file contents only. If the digest differs, leave the file in place and recover in a new store.

1. Keep the original store intact. In a separate shell, set `DECARABIA_HOME` to a new, empty directory outside that store.
2. Review the terms and run the [offline import](#offline-use) with the original project, bundle and reviewed lock. Supply the complete local source. You can use a directory from an intact view as `SOURCE` if it contains every required file at the expected relative path.
3. In the same shell, run `decarabia list`, then `decarabia verify PACKAGE` for each selected package and `decarabia doctor`. Check the generation IDs and diagnostics before using the new paths.

This import registers the selected packages in the new store. Other projects and the damaged blob remain in the original store.

## Rust library

| Module | What you can do today |
| --- | --- |
| [`decarabia::hub`](src/hub.rs) | Search and inspect models with the optional hub feature. |
| [`decarabia::offline::online`](src/offline/online.rs) | Run install or sync on a worker. Return false from the progress callback to cancel. |
| [`decarabia::offline`](src/offline.rs) | Resolve a bundle, import a generation, list packages, locate a view, verify its contents, and repair a registered generation offline. |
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

ASTAROT is the first planned integration. Other apps can use the Rust library too. Each app runs inference with its own engine.

The [initial proposal](docs/proposal.md) explains the scope of the project. The [version plan](docs/design.md) includes examples, failure handling, and the reasons behind the design decisions.

## License

The [MIT License](LICENSE) covers Decarabia itself. See the [third-party notices](THIRD-PARTY-NOTICES.txt) and [Rust standard library notices](COPYRIGHT-library.html) for external libraries. Models and related files have their own terms.
