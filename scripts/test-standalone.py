"""Standalone release archives must match their declared machine and source."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
import zipfile
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("standalone", ROOT / "scripts/standalone.py")
standalone = importlib.util.module_from_spec(spec)
spec.loader.exec_module(standalone)

class StandaloneTests(unittest.TestCase):
    def fixture(self, root, target="aarch64-apple-darwin"):
        binary = root / "binary"
        binary.write_bytes(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01" + b"native fixture")
        return standalone.pack(binary, target, root, "0.1.1", "a" * 40)

    def test_archive_contains_executable_licenses_and_exact_source_identity(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            archive = self.fixture(root)
            manifest = standalone.verify(root, "aarch64-apple-darwin", "0.1.1", "a" * 40)
            self.assertEqual(manifest["revision"], "a" * 40)
            self.assertEqual(manifest["version"], "0.1.1")
            with zipfile.ZipFile(archive) as z:
                self.assertEqual(set(z.namelist()), {"inference-engine", "LICENSE-MIT", "LICENSE-APACHE", "README.md"})
                self.assertTrue(z.getinfo("inference-engine").external_attr >> 16 & 0o111)
            self.assertEqual((root / (archive.name + ".sha256")).read_text(), manifest["archive_sha256"] + "  " + archive.name + "\n")

    def test_alpha_identity_is_rejected_before_any_archive_is_written(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            binary = root / "binary"
            binary.write_bytes(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01" + b"native fixture")
            with self.assertRaisesRegex(ValueError, "stable"):
                standalone.pack(binary, "aarch64-apple-darwin", root, "0.1.0-alpha.14", "a" * 40)
            self.assertFalse(list(root.glob("*.zip")))
            self.assertFalse(list(root.glob("*.json")))

    def test_wrong_machine_is_rejected_before_packaging(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            binary = root / "binary"
            binary.write_bytes(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01" + b"native fixture")
            with self.assertRaisesRegex(ValueError, "machine"):
                standalone.pack(binary, "x86_64-unknown-linux-gnu", root, "0.1.1", "a" * 40)
            self.assertFalse(list(root.glob("*.zip")))

    def test_tampered_archive_and_wrong_revision_fail(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            archive = self.fixture(root)
            with self.assertRaisesRegex(ValueError, "identity"):
                standalone.verify(root, "aarch64-apple-darwin", "0.1.1", "b" * 40)
            with archive.open("ab") as f:
                f.write(b"tampering")
            with self.assertRaisesRegex(ValueError, "checksum"):
                standalone.verify(root, "aarch64-apple-darwin", "0.1.1", "a" * 40)

    def test_homebrew_requires_every_declared_platform_and_rejects_intel_macos(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            with self.assertRaises((ValueError, FileNotFoundError)):
                standalone.homebrew(root, "0.1.1", "a" * 40)
            def verified(directory, target, version, revision):
                return {"archive": "inference-engine-" + target + ".zip", "archive_sha256": "c" * 64}
            with patch.object(standalone, "verify", side_effect=verified):
                formula = standalone.homebrew(root, "0.1.1", "a" * 40).read_text()
            self.assertIn("depends_on arch: :arm64", formula)
            self.assertIn('version "0.1.1"', formula)
            self.assertIn('sha256 "' + "c" * 64 + '"', formula)
            self.assertNotIn("x86_64-apple-darwin", formula)

    def test_preexisting_checksum_cannot_be_overwritten(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            binary = root / "binary"
            binary.write_bytes(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01")
            checksum = root / "inference-engine-aarch64-apple-darwin.zip.sha256"
            checksum.write_text("preserved original")
            with self.assertRaises(FileExistsError):
                standalone.pack(binary, "aarch64-apple-darwin", root, "0.1.1", "a" * 40)
            self.assertEqual(checksum.read_text(), "preserved original")

    def test_existing_formula_is_verified_never_repaired_in_place(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            formula = root / "inference-engine.rb"
            formula.write_text("preserved different formula")
            def verified(directory, target, version, revision):
                return {"archive": "inference-engine-" + target + ".zip", "archive_sha256": "c" * 64}
            with patch.object(standalone, "verify", side_effect=verified):
                with self.assertRaisesRegex(ValueError, "differs"):
                    standalone.homebrew(root, "0.1.1", "a" * 40)
            self.assertEqual(formula.read_text(), "preserved different formula")

    def test_binstall_resolves_only_our_exact_versioned_release_archive(self):
        import tomllib
        metadata = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["metadata"]["binstall"]
        self.assertEqual(metadata["pkg-url"], "{ repo }/releases/download/v{ version }/{ name }-{ target }.zip")
        self.assertEqual(metadata["disabled-strategies"], ["quick-install", "compile"])
        self.assertEqual(metadata["bin-dir"], "{ bin }{ binary-ext }")

if __name__ == "__main__":
    unittest.main()
