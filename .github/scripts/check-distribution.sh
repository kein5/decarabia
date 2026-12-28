#!/usr/bin/env bash
# Exercise Hub argument validation without requesting a model or credentials.
set -euo pipefail
binary=$1
case "$binary" in
    *.exe)
        imports=$(objdump -p "$binary" | awk '/DLL Name:/ {print tolower($NF)}')
        printf '%s\n' "$imports"
        grep -Fxq 'secur32.dll' <<<"$imports"
        if grep -Ei 'curl|libssl|libcrypto|zlib|libgcc|libstdc|winpthread' <<<"$imports"; then
            echo 'Unexpected DLL dependency in the standalone Windows build' >&2
            exit 1
        fi
        grep -Fq ' / curl/COPYING' THIRD-PARTY-NOTICES.txt
        grep -Fq ' / src/zlib/LICENSE' THIRD-PARTY-NOTICES.txt
        ;;
    *)
        imports=$(readelf -d "$binary" | grep NEEDED)
        echo "$imports"
        grep -Fq "[libcurl.so.4]" <<<"$imports"
        grep -Fq 'libcurl' LINUX-RUNTIME-NOTICES.txt
        ;;
esac
"$binary" --version
status=0
message=$("$binary" info repo@bad 2>&1) || status=$?
[[ $status == 2 && $message == *'expected repo or repo@full-commit'* ]]
