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

        # Only non-weak ELF version requirements constrain the glibc floor.
        required=$(LC_ALL=C readelf --wide --version-info "$binary" |
            awk '$2 == "Name:" && $3 ~ /^GLIBC_[0-9]/ && $5 != "WEAK" {print $3}' |
            sort -V | tail -n 1)
        if [[ -z "$required" ]]; then
            echo 'No required glibc version found in the Linux executable' >&2
            exit 1
        fi
        echo "Highest required glibc symbol version: $required"
        if ! printf '%s\n' "$required" GLIBC_2.34 | sort -VC; then
            echo "The Linux executable requires $required, above the supported GLIBC_2.34" >&2
            exit 1
        fi
        ;;
esac
"$binary" --version
status=0
message=$("$binary" info repo@bad 2>&1) || status=$?
[[ $status == 2 && $message == *'expected repo or repo@full-commit'* ]]
