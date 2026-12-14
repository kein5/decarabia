#!/usr/bin/env bash
set -euo pipefail

if (( $# != 2 )); then
    echo "Usage: $0 BASE HEAD" >&2
    exit 2
fi

pattern='^(feat|fix|docs|test|refactor|perf|build|ci|chore|style|revert)(\([^()]*[^()[:space:]][^()]*\))?!?: .*[^[:space:]]'
# Read the first line literally. Git's %s can join it to a following line.
git log --no-merges -z --format='%H %B' "$1..$2" -- | {
    status=0
    while IFS= read -r -d '' record; do
        message=${record#* }
        subject=${message%%$'\n'*}
        if [[ ! $subject =~ $pattern ]]; then
            printf '%s: invalid commit subject: %q\n' "${record%% *}" "$subject" >&2
            status=1
        fi
    done
    exit "$status"
}
