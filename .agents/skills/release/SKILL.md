---
name: release
description: Prepare, draft, publish or verify a Decarabia GitHub release. Use for version bumps, release notes, readiness checks, tag verification and post-publication readback.
---

# Release Decarabia

Work from the repository root. Follow [the distribution checklist](../../../docs/development.md#6-配布用アーカイブを作る) and [Release](../../../.github/workflows/release.yml). Stop at the requested stage. Only dispatch a release when authorized. Leave environment approval to the designated reviewer.

## Prepare the version PR

1. Set `VERSION` to the requested version without the leading v. Check GitHub for an existing draft, release or tag `v$VERSION`. If one exists, inspect its state and source before continuing. Never move a tag or overwrite a published release.
2. Update the package version in Cargo.toml. Run `cargo check` and review Cargo.lock for just the package version change. Update CHANGELOG.md and write `docs/release-notes-$VERSION.md` from changes since the previous tag. Include platform requirements and limits.
3. Regenerate and review notices per section 6. Run `mise run check:repo`, `cargo test --locked` and `cargo test --locked --features hub`. Wait for green CI and the version PR to land on main.

## Create and review the draft

Confirm the GitHub environment `release` requires approval before dispatch. Fetch origin/main, record the intended full commit as `SOURCE_SHA` and check its version and notes. Run `gh workflow run release.yml --ref main` once. Check the run SHA against `SOURCE_SHA`. Stop on mismatch or failure and inspect any existing draft before retrying.

The workflow builds both GNU archives with hub, attests them and creates a GitHub draft targeting that SHA. While publish waits, verify the draft tag name, target, notes and three assets. Follow section 6 in full, including SHA256SUMS, both provenance checks against SOURCE_SHA, notices, archive contents, version output and offline demos on both platforms.

**Block 0.2.0 publication until both [real-world checks](../../../docs/0.2.0-review.md) have recorded passing results.**

- On a physical Windows machine using ReFS, interrupt and resume a real model transfer. Verify the resulting hash and registration. A CI VHDX run is insufficient.
- Have the account holder use their own real account for a gated model. Confirm denial before approval and successful retrieval and verification after approval. Never record credentials.

Report missing evidence and keep publication paused. Once all checks pass, give the reviewer the run URL, SHA and results. Approval runs publish, which makes the draft public and creates the tag at its target. Do not push a separate tag.

## Read back the published release

Run `gh release view "v$VERSION" --json url,isDraft,isPrerelease,tagName,name,body,assets,publishedAt`. Confirm public stable status, publication time, title, notes and exact asset names against the reviewed draft. Fetch the remote tag with `git fetch origin "refs/tags/v$VERSION"` and compare `git rev-parse 'FETCH_HEAD^{commit}'` with SOURCE_SHA.

Download the public assets again into a fresh empty directory with `gh release download "v$VERSION" --dir "$DEST"`. Repeat the checksum and provenance checks there. Report the URL, tag, SHA and results. On any discrepancy, stop distribution and alert the maintainer before any further action.
