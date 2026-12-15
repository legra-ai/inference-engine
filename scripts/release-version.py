"""Cargo owns the stable version shared by Rust, Python, and npm."""
import json
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[1]

def python_version(version):
    if not re.fullmatch(r'(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}', version):
        raise ValueError('Expected a stable major.minor.patch release version')
    return version

def version():
    return tomllib.loads((ROOT / 'Cargo.toml').read_text())['workspace']['package']['version']

def check():
    current = version()
    native = python_version(current)
    package = json.loads((ROOT / 'package.json').read_text())
    if package['version'] != current or package['publishConfig']['tag'] != 'latest':
        raise ValueError('npm version/channel differs from the stable Cargo release')
    if package['name'] != 'inference-engine':
        raise ValueError('Unexpected npm package name')
    print(f'Cargo/npm: {current}; Python: {native}; npm tag: latest')

if __name__ == '__main__':
    check()
