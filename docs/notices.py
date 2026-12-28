"""Regenerate release notices from the locked Cargo graph and installed Rust."""
import json
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc")


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def dependencies():
    metadata = json.loads(run("cargo", "metadata", "--locked", "--offline", "--features", "hub",
                              "--format-version=1"))
    packages = {}
    for package in metadata["packages"]:
        if package["id"] in metadata["workspace_members"]:
            continue
        key = f"{package['name']} v{package['version']}"
        if key in packages:
            raise ValueError(f"Ambiguous crate source: {key}")
        packages[key] = package

    selected = set()
    for target in TARGETS:
        tree = run("cargo", "tree", "--locked", "--offline", "--features", "hub",
                   "--target", target,
                   "--edges", "normal", "--prefix", "none", "--no-dedupe", "--format", "{p}")
        selected.update(tree.splitlines()[1:])  # Skip Decarabia itself.
    for key in sorted(selected):
        package = packages[key]
        yield key, package["license"], Path(package["manifest_path"]).parent


def read(path):
    return path.read_text(encoding="utf-8").rstrip()


def main():
    version = tomllib.loads(read(ROOT / "mise.toml"))["tools"]["rust"]["version"]
    if run("rustc", "--version").split()[1] != version:
        raise ValueError(f"Use Rust {version} from mise.toml")
    rust = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
    library = rust / "COPYRIGHT-library.html"
    sections = [
        "Third-party notices for Decarabia\n"
        "The list covers normal dependencies with hub on Linux and Windows x86-64.\n"
        "We select MIT for each Cargo crate below. Unicode data and bundled native\n"
        "libraries (curl and zlib on Windows) have separate terms."
    ]
    for key, license_id, directory in dependencies():
        if license_id == "(MIT OR Apache-2.0) AND Unicode-3.0":
            files = ["LICENSE-MIT", "COPYRIGHT", "LICENSE-UNICODE"]
        elif license_id in {"MIT", "MIT OR Apache-2.0", "Apache-2.0 OR MIT",
                            "MIT/Apache-2.0", "Zlib OR Apache-2.0 OR MIT"}:
            names = {path.name for path in directory.iterdir() if path.is_file()}
            files = [next(name for name in ("LICENSE-MIT", "LICENSE-MIT.md", "license-mit",
                                            "LICENSE", "LICENSE.md") if name in names)]
        else:
            raise ValueError(f"Review {key}: {license_id}")
        if key.startswith("curl-sys "):
            files.append("curl/COPYING")
        elif key.startswith("libz-sys "):
            files.append("src/zlib/LICENSE")
        for filename in files:
            sections.append(f"{key} / {filename}\n\n{read(directory / filename)}")
        if key.startswith("curl-sys "):
            for filename in ("curl/lib/curlx/inet_ntop.c", "curl/lib/curlx/inet_pton.c"):
                header, marker, _ = read(directory / filename).partition('#include "curl_setup.h"')
                if not marker or "SPDX-License-Identifier: ISC" not in header:
                    raise ValueError(f"Review the ISC notice for {filename}")
                sections.append(f"{key} / {filename}\n\n{header.rstrip()}")
        if key.startswith("caseless "):
            header = read(directory / "CaseFolding.txt").splitlines()[:5]
            if header[0] != "# CaseFolding-16.0.0.txt":
                raise ValueError("Review the Unicode notice for CaseFolding")
            sections.append(f"{key} / CaseFolding.txt (Unicode-3.0)\n\n" + "\n".join(header))

    sections.append(
        f"Rust {version} standard library\n\n"
        "See COPYRIGHT-library.html for copyright holders, exceptions and dependency notices.\n"
        "That upstream inventory also covers components unused on these targets.\n"
        "We select Apache-2.0 for the standard library where offered, and MIT for\n"
        "its external dependencies where offered (Apache-2.0 over BSL-1.0).\n"
        "Additional terms still apply as listed there. The Unicode license below\n"
        "also covers the CaseFolding data identified above."
    )
    for name in ("Apache-2.0", "LLVM-exception", "Unicode-3.0"):
        sections.append(f"Rust {version} / licenses/{name}.txt\n\n{read(rust / 'licenses' / (name + '.txt'))}")

    html = library.read_bytes()
    (ROOT / library.name).write_bytes(html)
    (ROOT / "THIRD-PARTY-NOTICES.txt").write_text(
        "\n\n--------\n\n".join(sections) + "\n", encoding="utf-8", newline="\n"
    )


if __name__ == "__main__":
    main()
