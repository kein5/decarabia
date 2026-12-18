"""Linux manual import regression. See development.md for the disposable mount."""
import hashlib
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time

MIB = 1024**2
PACKAGES = ("demo/ja-asr", "demo/logmel")


def check(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def scenario(base, bundle, populated):
    home = base / "store"
    env = dict(os.environ, DECARABIA_HOME=str(home))

    def cli(*args, code=0):
        result = subprocess.run([binary, *args], cwd=bundle, env=env,
                                capture_output=True, text=True)
        check(result.returncode == code, result)
        return result.stderr if code else result.stdout

    def plan(lock):
        cli("resolve", "project", ".", lock, "onnxruntime", "1.18.0", "onnx")
        digest = hashlib.sha256((bundle / lock).read_bytes()).hexdigest()
        return ["import", "project", ".", lock, "import", "--accept", digest]

    def snapshot():
        listing = cli("list")
        paths = [cli("path", p, code=0 if listing else 2) for p in PACKAGES]
        if listing:
            for package in PACKAGES:
                cli("verify", package)
        with sqlite3.connect(home / "db.sqlite3") as db:
            rows = list(db.execute("SELECT * FROM current ORDER BY package"))
            dump = list(db.iterdump())
        print("current", rows, "verified" if listing else "empty")
        return listing, paths, rows, dump

    def diagnostic(error):
        check("NO_SPACE" in error and str(home) in error
              and "Free space and retry import" in error, error)

    def fill(leave):
        with filler.open("xb") as file:
            os.posix_fallocate(file.fileno(), 0, shutil.disk_usage(base).free - leave * MIB)

    shutil.copytree(Path(__file__).resolve().parents[1] / "tests/fixtures/demo", bundle)
    (bundle / "project").write_text("""schema_version = 1
[project]
id = "voice"
[[requirements]]
id = "demo/ja-asr"
variant = "onnx-cpu"
version = "^1"
""")
    if populated:
        cli(*plan("old"))
    before = snapshot()
    check(len(before[2]) == (2 if populated else 0), before[:3])
    model = bundle / "import/ja-asr/asr/model.onnx"
    old = hashlib.sha256(model.read_bytes()).hexdigest()
    data = b"x" * (32 * MIB)
    digest = hashlib.sha256(data).hexdigest()
    model.write_bytes(data)
    manifest = bundle / "catalog/ja-asr.toml"
    manifest.write_text(manifest.read_text().replace("1.2.0", "1.2.1")
                        .replace(old, digest).replace("size = 22", f"size = {len(data)}", 1))
    args = plan("new")
    filler = base / "filler"
    fill(80)
    error = cli(*args, code=4)
    print("preflight exit 4:", error, end="")
    diagnostic(error)
    check("need " in error, error)
    check(snapshot() == before and not list((home / "staging").glob("*")), "preflight")
    filler.unlink()

    # Slow directory creation so the filler can start after the capacity check.
    # No return values or errors are injected.
    trace = bundle / "trace"
    command = ["strace", "-yy", "-s", "12", "-o", trace,
               "-e", "trace=mkdir,write,writev,copy_file_range,sendfile,fsync",
               "-e", "inject=mkdir:delay_exit=100ms", binary, *args]
    with subprocess.Popen(command, cwd=bundle, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True) as proc:
        while proc.poll() is None and not list((home / "staging").glob("*")):
            time.sleep(0.005)
        if proc.poll() is not None:
            raise RuntimeError(("import ended before filling", proc.communicate()))
        fill(40 if populated else 8)
        output, error = proc.communicate(timeout=60)
    print("write exit", proc.returncode, error, end="")
    target = "/view/demo/ja-asr/asr/model.onnx" if populated else f"/{digest}.part"
    writes = [line for line in trace.read_text().splitlines()
              if target in line and not line.startswith("mkdir")]
    failed = next((i for i, line in enumerate(writes) if "ENOSPC" in line), None)
    check(failed is not None, writes[-3:])
    successful = [line for line in writes[:failed]
                  if line.rsplit(" = ", 1)[-1].isdigit() and int(line.rsplit(" = ", 1)[-1]) > 0]
    check(successful, "no successful write before ENOSPC")
    print("partial write and failure:", successful[-1], writes[failed], sep="\n")
    diagnostic(error)
    check(proc.returncode == 4 and not output, error)
    check(snapshot() == before, "registration or visibility changed")
    check(not list((home / "staging").glob("*")), "staging residue")
    check(len(list((home / "views").glob("*"))) == int(populated), "unexpected view")
    blob = home / "blobs" / "sha256" / digest[:2] / digest
    check(blob.exists() == populated, "unexpected blob state")
    for file in sorted(home.rglob("*")):
        if file.is_file():
            relative = file.relative_to(home)
            if relative.parts[0] in ("terms", "blobs"):
                check(hashlib.sha256(file.read_bytes()).hexdigest() == file.name, file)
            print(relative, file.stat().st_size)
    filler.unlink()
    generation = cli(*args).strip()
    after = snapshot()
    check("demo/ja-asr 1.2.1" in after[0] and len(after[2]) == 2
          and all(row[1] == generation for row in after[2]), after[:3])
    print("retry verified", generation)


volume = Path(sys.argv[1]).resolve(strict=True)
binary = Path(sys.argv[2]).resolve(strict=True)
kind = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-M", volume], text=True).strip()
size = shutil.disk_usage(volume).total
check(os.getuid() != 0 and volume != Path("/") and kind in ("tmpfs", "ext4")
      and 200 * MIB <= size <= 256 * MIB and not set(volume.iterdir()) - {volume / "lost+found"},
      "requires a dedicated, empty 256 MiB tmpfs or ext4 mount and a regular user")
print(kind, size, "uid", os.getuid())
for existing in (False, True):
    with tempfile.TemporaryDirectory(dir=volume) as root, tempfile.TemporaryDirectory() as tmp:
        scenario(Path(root), Path(tmp) / "bundle", existing)
