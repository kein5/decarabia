#!/usr/bin/env bash
# Disposable Ubuntu runner. Only the newly created image is formatted.
set -euo pipefail
work=$(mktemp -d)
volume="$work/volume"
test_log="$work/test.log"
mkdir "$volume"
cleanup() {
    if mountpoint -q "$volume"; then
        sudo umount "$volume" || return 1
    fi
    rm -f "$work/store.img" "$test_log"
    rmdir "$volume" "$work"
}
trap cleanup EXIT
truncate -s 1G "$work/store.img"
mkfs.ext4 -q -E "root_owner=$(id -u):$(id -g)" "$work/store.img"
sudo mount -t ext4 -o loop,nodev,nosuid "$work/store.img" "$volume"
findmnt --mountpoint "$volume" --types ext4
export TMPDIR="$volume"

run_tests() {
    cargo test --locked "$@" --format pretty --color never | tee "$test_log"
    if ! grep -Eq '^test result: ok\. [1-9][0-9]* passed;' "$test_log"; then
        echo "No tests passed for cargo test --locked $*" >&2
        return 1
    fi
}

run_tests --lib -- --ignored --exact offline::clone::probe_block_clone --nocapture
run_tests --test offline --
run_tests --features hub --lib offline::transfer:: -- --nocapture --show-output
resume_test=offline::transfer::tests::resume_after_process_exit
if ! grep -Fxq "    $resume_test" "$test_log"; then
    echo "Transfer suite did not report a pass for $resume_test" >&2
    exit 1
fi
