Decarabia manages local AI model packages on Linux and Windows. In 0.2.0 you can review and download files from Hugging Face Hub and GitHub Releases. You can still install from a local catalog without a network connection. Decarabia does not run inference.

The command is `decarabia` (`decarabia.exe` on Windows). Run `decarabia --version` to check for `decarabia 0.2.0`.

## What 0.2.0 does

- Find a model with `search` and inspect its files with `info`. Run `install` without `--accept` to review the files, sizes, and terms before downloading. For gated files, request access on the Hub and set `HF_TOKEN` for the approved account.
- Choose assets from a specific GitHub release with `github:OWNER/REPO@TAG`. The lock records the source of each SHA-256 digest. If the source supplies no digest, Decarabia records the hash of the first approved download.
- Repeat the approved command after a transfer stops. Decarabia checks the server's response before it reuses a partial file. Keep the bundle. To reproduce an installation with `sync`, use the final lock digest. It differs from the review hash.
- Filter `list` by task, language, personal tag, or Hub tag. Run `verify` to check a generation against its lock. Run `doctor` to find damaged registrations or interrupted work.
- Use `remove PACKAGE --project OWNER` to unregister a package for one project. Run `gc --dry-run` to see how much space unused generations and blobs occupy. Close applications using old paths before running `gc`.

If the license terms are unknown, `install` requires a separate `--accept-unknown` with the same review hash. Acknowledging unknown terms does not grant permission to use a model.

Try the [Hub example](https://github.com/kein5/decarabia/blob/v0.2.0/README.md#try-a-hub-model) or the [offline demo](https://github.com/kein5/decarabia/blob/v0.2.0/README.md#offline-demo). The demo files are in the source tree. Review both sets of demo terms before approving the lock.

Keep a private local store on one filesystem. Before upgrading from 0.1.0, back up the database and files together. Existing installations keep their registrations but do not gain task or language labels. Run `decarabia list` without filters to find them. Garbage collection is manual. Decarabia does not track open files in other applications or repair a damaged store automatically.

## Supported environments

Both x86-64 archives include Hub support. Linux requires glibc 2.34 or newer and the system `libcurl.so.4`. Install a CA certificate bundle for HTTPS. The Windows GNU build links curl and zlib statically and uses Windows for TLS. When building from source, use `--features hub` to enable online commands.

We ran the [offline demo](https://github.com/kein5/decarabia/actions/runs/52689367484) on Ubuntu 22.04 and Windows Server 2025 using test archives built from `7e9932a`. On each system, the extracted CLI registered two packages in the same generation. `verify` checked three files and `doctor` reported `ok`.

The same Linux executable also passed the offline demo in an AlmaLinux 9.9 container with glibc 2.34. The loader printed `no version information available` for `libcurl.so.4`. Check the command's exit status and any other messages. `gc` kept the registered files intact. After we removed the registration, the preview and the actual collection both reported four objects.

The maintainer confirmed that a real model transfer resumed after an interruption on a physical Windows machine using ReFS. The file hash and package registration passed verification. A separate test used synthetic data on a ReFS virtual disk.

On Linux, Hugging Face Hub denied access to one `black-forest-labs/FLUX.1-dev` file before account approval. The authenticated request returned HTTP 403 with `GatedRepo`, and `install` exited with code 3. After approval, `install` exited with code 0 in a fresh store. The downloaded file matched the Hub and lock SHA-256 digests. `verify` checked one file and `doctor` reported `ok`.

## What hasn't been verified

The AlmaLinux container test used local files only. It did not exercise HTTPS.

The [gated test](https://github.com/kein5/decarabia/blob/v0.2.0/docs/0.2.0-review.md#ゲート付きモデルの取得) used Linux build `96235e4` and only the 167,666,902-byte VAE file. It did not cover private repositories or gated downloads on Windows. We did not repeat the account test after changing how Decarabia opens lock files and partial downloads.

Linux transfer recovery passed on a loop-mounted ext4 filesystem. Recovery on a dedicated physical ext4 partition remains untested.

## Downloads

- `decarabia-0.2.0-x86_64-unknown-linux-gnu.tar.gz` for Linux x86-64
- `decarabia-0.2.0-x86_64-pc-windows-gnu.zip` for Windows x86-64
- `SHA256SUMS` for both archives

Check the download before extracting it. If you have all three files, run `sha256sum -c SHA256SUMS` in their directory. In PowerShell, run `Get-FileHash -Algorithm SHA256 .\decarabia-0.2.0-x86_64-pc-windows-gnu.zip` and compare the result with the ZIP entry in `SHA256SUMS`.

Both archives include the executable, the MIT license, `THIRD-PARTY-NOTICES.txt`, and `COPYRIGHT-library.html`. Linux also includes `LINUX-RUNTIME-NOTICES.txt`. Windows includes `COPYING.MinGW-w64-runtime.txt`.

The MIT license covers Decarabia. Check each model's terms separately.

## Release decisions

Both acceptance checks passed. The maintainer approved 0.2.0 for GitHub Releases. The decision on crates.io is deferred until 1.0.0.
