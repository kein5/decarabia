"""Compare a trusted ASTAROT commit with the reviewed VAD catalog projection."""

import argparse
import difflib
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent


def export(repo, commit, work):
    git = ["git", "--no-replace-objects", "-C", repo]
    env = {**os.environ, "GIT_NO_LAZY_FETCH": "1"}
    if subprocess.check_output(git + ["cat-file", "-t", commit], env=env).strip() != b"commit":
        raise SystemExit("Expected a commit object")

    def read(path):
        return subprocess.check_output(git + ["show", f"{commit}:native/{path}"], env=env)

    catalog = read("ops/src/downloads/catalog.rs").decode("utf-8")
    versions = re.findall(r'^pub const CATALOG_VERSION: &str = "([^"]+)";$', catalog, re.M)
    if len(versions) != 1:
        raise SystemExit("Expected one literal CATALOG_VERSION")
    for source in ("lib.rs", "entries.rs", "voicevox.rs"):
        (work / source).write_bytes(read("model-catalog/src/" + source))

    rustc = ["rustc", "--edition=2024"]
    crate = "astarot_model_catalog"
    library = f"lib{crate}.rlib"
    subprocess.run(rustc + ["--crate-name", crate, "--crate-type", "rlib", "lib.rs",
                             "-o", library], cwd=work, check=True)
    binary = work / ("export.exe" if os.name == "nt" else "export")
    subprocess.run(rustc + [HERE / "export.rs", "--extern", f"{crate}={library}",
                             "-o", binary], cwd=work, check=True)
    return subprocess.check_output([binary, versions[0]], cwd=work, encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path, help="local ASTAROT repository")
    parser.add_argument("commit", help="full reviewed commit SHA (compiles and runs catalog code)")
    args = parser.parse_args()
    if not re.fullmatch("[0-9a-f]{40}", args.commit):
        parser.error("expected a full commit SHA")
    with tempfile.TemporaryDirectory() as tmp:
        actual = export(args.repo, args.commit, Path(tmp))
    expected = (HERE / "reviewed.toml").read_text(encoding="utf-8")
    if tomllib.loads(expected) != tomllib.loads(actual):
        sys.stderr.writelines(difflib.unified_diff(
            expected.splitlines(True), actual.splitlines(True), "reviewed.toml", args.commit
        ))
        return 1
    sys.stdout.buffer.write(actual.encode("utf-8"))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
