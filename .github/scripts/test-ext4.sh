#!/usr/bin/env bash
# Disposable Ubuntu runner. Only the newly created image is formatted.
set -euo pipefail
work=$(mktemp -d)
volume="$work/volume"
mkdir "$volume"
cleanup() {
    if mountpoint -q "$volume"; then
        sudo umount "$volume" || return 1
    fi
    rm -f "$work/store.img"
    rmdir "$volume" "$work"
}
trap cleanup EXIT
truncate -s 1G "$work/store.img"
mkfs.ext4 -q -E "root_owner=$(id -u):$(id -g)" "$work/store.img"
sudo mount -t ext4 -o loop,nodev,nosuid "$work/store.img" "$volume"
findmnt --mountpoint "$volume" --types ext4
export TMPDIR="$volume"
cargo test --locked --lib offline::clone::probe_block_clone -- --ignored --nocapture
cargo test --locked --test offline
cargo test --locked --features hub --lib offline::transfer:: -- --nocapture
