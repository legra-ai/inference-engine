"""Build, verify and publish the CLI's immutable native release archives."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import stat
import struct
import subprocess
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
REPOSITORY = "https://github.com/legra-ai/inference-engine"
TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
           "aarch64-apple-darwin", "x86_64-pc-windows-msvc")
MAX_BINARY = 512 * 1024 * 1024


def identity(version, revision):
    runpy.run_path(str(ROOT / "scripts/release-version.py"))["python_version"](version)
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("Expected an exact source revision")


def executable(target):
    if target not in TARGETS:
        raise ValueError(f"Unsupported native target: {target}")
    return "inference-engine.exe" if target.endswith("windows-msvc") else "inference-engine"


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def machine(header, target):
    executable(target)
    if target.endswith("linux-gnu"):
        expected = 183 if target.startswith("aarch64") else 62
        valid = (len(header) >= 20 and header[:6] == b"\x7fELF\x02\x01"
                 and struct.unpack_from("<H", header, 18)[0] == expected)
    elif target.endswith("apple-darwin"):
        valid = (len(header) >= 8 and header[:4] == b"\xcf\xfa\xed\xfe"
                 and struct.unpack_from("<I", header, 4)[0] == 0x0100000C)
    else:
        offset = struct.unpack_from("<I", header, 60)[0] if len(header) >= 64 else len(header)
        valid = (header[:2] == b"MZ" and len(header) >= offset + 6
                 and header[offset:offset + 4] == b"PE\0\0"
                 and struct.unpack_from("<H", header, offset + 4)[0] == 0x8664)
    if not valid:
        raise ValueError(f"Executable machine does not match {target}")


def pack(binary, target, output, version, revision):
    identity(version, revision)
    name = executable(target)
    if not 0 < binary.stat().st_size <= MAX_BINARY:
        raise ValueError("Invalid native executable size")
    with binary.open("rb") as source:
        machine(source.read(4096), target)
    output.mkdir(parents=True, exist_ok=True)
    archive = output / f"inference-engine-{target}.zip"
    for path in (archive, output / (archive.name + ".sha256"),
                 output / f"inference-engine-{target}.json"):
        if path.exists():
            raise FileExistsError(f"Native release file already exists: {path}")
    # The enclosing release tag fixes the version; never replace an archive.
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as packed:
        info = zipfile.ZipInfo.from_file(binary, arcname=name)
        info.external_attr = (stat.S_IFREG | 0o755) << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        with binary.open("rb") as source, packed.open(info, "w") as destination:
            while block := source.read(1024 * 1024):
                destination.write(block)
        for license_name in ("LICENSE-MIT", "LICENSE-APACHE", "README.md"):
            packed.write(ROOT / license_name, license_name)
    checksum = digest(archive)
    (output / (archive.name + ".sha256")).write_text(checksum + "  " + archive.name + "\n")
    manifest = {"version": version, "revision": revision, "target": target,
                "archive": archive.name, "archive_sha256": checksum,
                "binary_sha256": digest(binary)}
    (output / f"inference-engine-{target}.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return archive


def verify(directory, target, version, revision):
    identity(version, revision)
    name = executable(target)
    manifest_path = directory / f"inference-engine-{target}.json"
    if manifest_path.stat().st_size > 4096:
        raise ValueError("Oversized native manifest")
    manifest = json.loads(manifest_path.read_text())
    archive_name = f"inference-engine-{target}.zip"
    expected = {"version": version, "revision": revision, "target": target, "archive": archive_name}
    if any(manifest.get(key) != value for key, value in expected.items()):
        raise ValueError("Native archive identity mismatch")
    archive = directory / archive_name
    if digest(archive) != manifest["archive_sha256"]:
        raise ValueError("Native archive checksum mismatch")
    if (directory / (archive_name + ".sha256")).read_text() != manifest["archive_sha256"] + "  " + archive_name + "\n":
        raise ValueError("Native checksum file mismatch")
    with zipfile.ZipFile(archive) as packed:
        if len(packed.namelist()) != 4 or set(packed.namelist()) != {name, "LICENSE-MIT", "LICENSE-APACHE", "README.md"}:
            raise ValueError("Unexpected native archive contents")
        entry = packed.getinfo(name)
        if not 0 < entry.file_size <= MAX_BINARY or not entry.external_attr >> 16 & 0o111:
            raise ValueError("Invalid archived executable")
        with packed.open(name) as source:
            machine(source.read(4096), target)
        with packed.open(name) as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != manifest["binary_sha256"]:
                raise ValueError("Archived executable checksum mismatch")
        for license_name in ("LICENSE-MIT", "LICENSE-APACHE"):
            if packed.read(license_name) != (ROOT / license_name).read_bytes():
                raise ValueError("Native archive license mismatch")
    return manifest


def smoke(binary, version):
    actual = subprocess.check_output([str(binary), "--version"], text=True).strip()
    if actual != "inference-engine " + version:
        raise ValueError("Installed executable version mismatch")
    with tempfile.TemporaryDirectory() as directory:
        source = Path(directory) / "input.ttl"
        source.write_text("<urn:person> a <urn:Child> . <urn:Child> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Parent> .")
        result = subprocess.check_output([str(binary), "--quiet", "--profile", "rdfs-subclass",
                                          "--no-metadata", "--emit", "inferred", str(source)], text=True)
        expected = "<urn:person> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Parent> ."
        if result.strip() != expected:
            raise ValueError("Installed executable inference failed")


def build(target, output, revision):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    identity(version, revision)
    name = executable(target)
    env = dict(os.environ)
    if target.endswith("apple-darwin"):
        env["MACOSX_DEPLOYMENT_TARGET"] = "11.0"
    elif target.endswith("windows-msvc"):
        env["RUSTFLAGS"] = env.get("RUSTFLAGS", "") + " -C target-feature=+crt-static"
    target_dir = ROOT / "target"
    subprocess.run(["cargo", "build", "--locked", "--release", "--bin", "inference-engine",
                    "--target", target, "--target-dir", str(target_dir)], cwd=ROOT, env=env, check=True)
    archive = pack(target_dir / target / "release" / name, target, output, version, revision)
    verify(output, target, version, revision)
    with tempfile.TemporaryDirectory() as directory, zipfile.ZipFile(archive) as packed:
        binary = Path(directory) / name
        packed.extract(name, directory)
        binary.chmod(0o755)
        smoke(binary, version)


def homebrew(directory, version, revision):
    manifests = {target: verify(directory, target, version, revision)
                 for target in TARGETS if not target.endswith("windows-msvc")}
    lines = ["class InferenceEngine < Formula", '  desc "Native RDF inference engine"',
             '  homepage "https://legra-ai.github.io/inference-engine/"',
             f'  version "{version}"', '  license any_of: ["MIT", "Apache-2.0"]', ""]
    for os_name, targets in (("macos", TARGETS[2:3]), ("linux", TARGETS[:2])):
        lines += [f"  on_{os_name} do"]
        if os_name == "macos":
            lines += ["    depends_on arch: :arm64"]
        for target in targets:
            manifest = manifests[target]
            arch = "arm" if target.startswith("aarch64") else "intel"
            lines += [f"    on_{arch} do", f'      url "{REPOSITORY}/releases/download/v{version}/{manifest["archive"]}"',
                      f'      sha256 "{manifest["archive_sha256"]}"', "    end"]
        lines += ["  end", ""]
    lines += ["  def install", '    bin.install "inference-engine"', "  end", "", "  test do",
              '    assert_match version.to_s, shell_output("#{bin}/inference-engine --version")', "  end", "end", ""]
    path = directory / "inference-engine.rb"
    content = "\n".join(lines)
    if path.exists():
        if path.read_text() != content:
            raise ValueError("Homebrew formula differs from native manifests")
    else:
        path.write_text(content)
    return path


def inventory(directory, version, revision):
    files = []
    for target in TARGETS:
        manifest = verify(directory, target, version, revision)
        files += [directory / manifest["archive"], directory / (manifest["archive"] + ".sha256"),
                  directory / f"inference-engine-{target}.json"]
    formula = directory / "inference-engine.rb"
    if not formula.is_file():
        raise ValueError("Missing Homebrew formula")
    homebrew(directory, version, revision)
    return [*files, formula]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("build", "homebrew", "upload"))
    parser.add_argument("--target", choices=TARGETS)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--revision", required=True)
    args = parser.parse_args()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if args.command == "build":
        if args.target is None:
            parser.error("build requires --target")
        build(args.target, args.output.resolve(), args.revision)
    elif args.command == "homebrew":
        homebrew(args.output, version, args.revision)
    else:
        for path in inventory(args.output, version, args.revision):
            assets = json.loads(subprocess.check_output(["gh", "release", "view", "v" + version, "--json", "assets"], text=True))["assets"]
            existing = [entry for entry in assets if entry["name"] == path.name]
            if existing:
                with tempfile.TemporaryDirectory() as directory:
                    subprocess.run(["gh", "release", "download", "v" + version, "--pattern", path.name, "--dir", directory], check=True)
                    if digest(Path(directory) / path.name) != digest(path):
                        raise ValueError("Existing release asset identity differs: " + path.name)
            else:
                subprocess.run(["gh", "release", "upload", "v" + version, str(path)], check=True)


if __name__ == "__main__":
    main()
