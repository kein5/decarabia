"""Validate package TOML as data, without fetching artifacts or accepting terms."""

import json
from pathlib import Path
import tomllib
import unittest
from unittest.mock import patch

from jsonschema import Draft202012Validator


ROOT = Path(__file__).resolve().parents[1]
DEMO = ROOT / "tests/fixtures/demo/catalog"


def load(path):
    with path.open("rb") as stream:
        return tomllib.load(stream)


class ManifestV1(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        schema = json.loads((ROOT / "schemas/manifest-v1.schema.json").read_text("utf-8"))
        Draft202012Validator.check_schema(schema)
        cls.validator = Draft202012Validator(schema)

    def test_manifests(self):
        for directory in (ROOT / "examples/manifests", DEMO):
            files = sorted(directory.glob("*.toml"))
            self.assertTrue(files, directory)
            for path in files:
                with self.subTest(manifest=path.name):
                    self.validator.validate(load(path))

    def test_required_and_unknown_fields(self):
        manifest = load(DEMO / "ja-asr.toml")
        variant = manifest["variants"][0]
        artifact = variant["artifacts"][0]
        for table, required, extra in [
            (manifest, "license", "hooks"),
            (manifest["package"], "tasks", "description"),
            (manifest["license"], "text_sha256", "terms"),
            (variant, "format", "command"),
            (variant["requirements"], "runtime", "runtimes"),
            (artifact, "sha256", "install"),
            (artifact["source"], "file", "url"),
            (variant["dependencies"][0], "variant", "optional"),
        ]:
            with self.subTest(missing=required), patch.dict(table):
                del table[required]
                self.assertFalse(self.validator.is_valid(manifest))
            with self.subTest(unknown=extra), patch.dict(table, {extra: "unexpected"}):
                self.assertFalse(self.validator.is_valid(manifest))

    def test_invalid_values(self):
        manifest = load(DEMO / "ja-asr.toml")
        package = manifest["package"]
        variant = manifest["variants"][0]
        artifact = variant["artifacts"][0]
        source = artifact["source"]
        for table, key, bad in [
            (manifest, "schema_version", [2, "1", True]),
            (manifest, "variants", [[]]),
            (package, "id", ["model", "Test/name", "a/b/c"]),
            (package, "version", ["01.0.0", "1.2", "1.0.0-beta", "1.0.0+b"]),
            (package, "tasks", [[" "], ["asr", 1]]),
            (manifest["license"], "requires_acceptance", [1, "false"]),
            (manifest["license"], "redistribution", ["yes"]),
            (manifest["license"], "url", [
                "http://example.org", "https://user@host/", "https:///file", "https://host:65536"
            ]),
            (variant, "id", ["-cpu", "ONNX", "a/b"]),
            (variant, "format", ["", " .PT ", "bin", "CkPt.TAR.gz"]),
            (variant["requirements"], "estimated_vram_mib", [-1, False]),
            (variant["requirements"], "estimated_ram_mib", [-1, "32"]),
            (variant, "artifacts", [[], [variant["artifacts"][1]]]),
            (variant["dependencies"][0], "id", ["no-namespace"]),
            (variant["dependencies"][0], "variant", ["", "a/b"]),
            (artifact, "sha256_origin", ["manual"]),
            (artifact, "size", [0, -1, 1.5, 2**63]),
            (artifact, "sha256", ["a" * 63, "A" * 64, "z" * 64]),
            (artifact, "path", [
                "/file", "../file", "x//y", "dir/AUX.txt", "a/LPT³", "a\u0085/b", "dir./x", "x ", "x.pth"
            ]),
            (source, "kind", ["hub", "https", "github-release"]),
            (source, "repo", [".bad", "a/b/c", "bad--name", "org/repo.git"]),
            (source, "revision", ["main", "0" * 39, "z" * 40, "1" * 40 + "\n"]),
            (source, "file", ["./file", "file\\name", "model.PT.gz"]),
        ]:
            for value in bad:
                with self.subTest(key=key, value=value), patch.dict(table, {key: value}):
                    self.assertFalse(self.validator.is_valid(manifest))

    def test_empty_lists_and_zero_estimates_are_valid_at_pin_time(self):
        manifest = load(DEMO / "ja-asr.toml")
        manifest["package"].update(tasks=[], languages=[], hub_tags=[])
        variant = manifest["variants"][0]
        variant["dependencies"] = []
        variant["requirements"].update(os=[], arch=[], estimated_ram_mib=0, estimated_vram_mib=0)
        variant["artifacts"][0]["source"]["revision"] = "A" * 40
        self.validator.validate(manifest)

    def test_github_release_and_optional_file_license(self):
        manifest = load(DEMO / "logmel.toml")
        artifact = manifest["variants"][0]["artifacts"][0]
        artifact["license"] = manifest["license"].copy()
        artifact["source"] = {
            "kind": "github-release", "repo": "demo/model", "tag": "v1", "asset": "model.onnx"
        }
        for origin in ("source-guaranteed", "source-api", "hub-api", "first-download"):
            artifact["sha256_origin"] = origin
            self.validator.validate(manifest)
        for field, invalid in [("repo", "model"), ("tag", "v..1"), ("asset", "sub/file")]:
            with self.subTest(field=field), patch.dict(artifact["source"], {field: invalid}):
                self.assertFalse(self.validator.is_valid(manifest))
        del artifact["license"]["requires_acceptance"]
        self.assertFalse(self.validator.is_valid(manifest))

    def test_file_names_and_bin_policy(self):
        manifest = load(DEMO / "logmel.toml")
        variant = manifest["variants"][0]
        artifact = variant["artifacts"][0]
        source = artifact["source"]
        source["url"] = "https://example.org/model.bin.tar.gz?name=query.pt"
        for fmt in ("onnx", "GGUF", " safetensors ", "\u0085onnx"):
            variant["format"] = fmt
            self.validator.validate(manifest)
        # Rust trims U+0085, but not U+001C or U+FEFF. Regex whitespace varies by engine.
        for fmt in ("custom", "\u001connx", "\ufeffgguf"):
            variant["format"] = fmt
            self.assertFalse(self.validator.is_valid(manifest))
        variant["format"] = "custom"
        source["url"] = "https://example.org/model.onnx?name=query.pt"
        self.validator.validate(manifest)
        artifact["path"] = "model.BIN"
        self.assertFalse(self.validator.is_valid(manifest))
        variant["format"] = "onnx"
        source["url"] = "https://example.org/model.pkl.xz#data"
        self.assertFalse(self.validator.is_valid(manifest))


if __name__ == "__main__":
    unittest.main()
