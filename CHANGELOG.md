# Changelog

## 0.2.0

### Downloads

- Search Hugging Face Hub with `search`. Use `info` to inspect a model and `install` to review the files, sizes, and terms before downloading. Gated files require access on the Hub and an `HF_TOKEN` for that account.
- Select assets from a specific GitHub release with `github:OWNER/REPO@TAG`. Use `sync` to fetch the files in a reviewed lock.
- Record where each SHA-256 digest came from. If the source provides no digest, pin the hash of the first approved download. Resume interrupted transfers from a checkpoint when the server confirms the file is unchanged.
- Reject pickle extensions even when followed by a compression suffix. Manifests can list `.bin` files only for ONNX, SafeTensors, or GGUF variants. These checks use names and declarations. They do not inspect the file format.

### Local stores

- Filter `list` by task, language, personal tag, or Hub tag. Add and remove personal tags with `tag`.
- Use `remove PACKAGE --project OWNER` to unregister a package for one project. Preview unused generations and blobs with `gc --dry-run` before reclaiming space with `gc`.
- Use `doctor` to find interrupted work and damaged registrations. `verify` checks the saved lock, file index, license texts, installed files, and stored blobs. Collection stops if the index for a registered generation disagrees with its lock.
- Stop initialization if the database is missing or empty while store data remains. Reject unsupported database and lock versions. Stop before opening a broken symbolic link in place of a lock file or a partial download.

### Distribution and testing

- Enable `hub` in both x86-64 archives. The Linux binary uses the system `libcurl.so.4`. The Windows GNU build uses a pinned WinLibs toolchain. Default source builds remain offline.
- Test interrupted downloads on a physical Windows machine using ReFS. A real model transfer resumed and passed the hash and registration checks.
- Test a gated [FLUX.1-dev download](docs/0.2.0-review.md#ゲート付きモデルの取得) on Linux. The Hub denied access before approval and the file passed verification afterward.
- Add an offline [ASTAROT catalog check](tools/astarot/README.md) for `silero-vad-v62`. It compares metadata without downloading the model.

## 0.1.0 (2026-12-19 JST)

[GitHub release](https://github.com/kein5/decarabia/releases/tag/v0.1.0)

- Use `decarabia` as the executable name on both platforms.
- Resolve a local project against a trusted catalog. Review the selected packages, dependencies, target compatibility, license texts and space estimate before approving the lock.
- Import local artifacts after checking the lock and any required approval. Check available space, verify content, copy independent views and register the generation in SQLite.
- List installed packages, locate the current directory and verify a generation against its blobs.
- Use extended Windows paths for the store database and report store failures separately from verification failures.

Version 0.1.0 worked offline and did not include downloads, automatic recovery, or garbage collection.
