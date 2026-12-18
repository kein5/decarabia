# Changelog

## 0.1.0 (unreleased)

- Use `decarabia` as the executable name on both platforms.
- Resolve a local project against a trusted catalog. Review the selected packages, dependencies, target compatibility, license texts and space estimate before approving the lock.
- Import local artifacts after checking the lock and any required approval. Check available space, verify content, copy independent views and register the generation in SQLite.
- List installed packages, locate the current directory and verify a generation against its blobs.
- Use extended Windows paths for the store database and report store failures separately from verification failures.

Downloads, automatic recovery and garbage collection remain outside this release.
