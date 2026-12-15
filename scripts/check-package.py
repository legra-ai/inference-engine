"""Verify distributable content and release metadata before registry publication."""
from email.parser import Parser
from pathlib import Path
import runpy
import sys
import subprocess
import tempfile
import tarfile
import zipfile


def check(path):
    if path.suffix == '.whl':
        with zipfile.ZipFile(path) as archive:
            names = archive.namelist()
            metadata = archive.read(next(name for name in names if name.endswith('.dist-info/METADATA'))).decode()
        release = runpy.run_path(str(Path(__file__).with_name('release-version.py')))
        expected = release['python_version'](release['version']())
        if Parser().parsestr(metadata)['Version'] != expected:
            raise ValueError('Python wheel version differs from the Cargo release version')
        if not any(name.endswith(('.so', '.pyd')) for name in names):
            raise ValueError('Missing native Python extension')
    else:
        with tarfile.open(path) as archive:
            names = archive.getnames()
        if not any(name.endswith('/tests/public_api.rs') for name in names):
            raise ValueError('Source distribution omits public API regression tests')
        if not any(name.endswith('/src/lib.rs') for name in names):
            raise ValueError('Source distribution omits Rust implementation')
        if not any(name.endswith('/build.rs') for name in names):
            raise ValueError('Source distribution omits required Cargo build script')
        # Compare with the authoritative checkout that produced this distribution.
        # A metadata-only Cargo probe cannot detect excluded Rust module files.
        root = Path(__file__).resolve().parents[1]
        prefix = next(name[:-len('src/lib.rs')] for name in names
                      if name.endswith('/src/lib.rs') and len(name.split('/')) == 3)
        for source in (root / 'src').rglob('*.rs'):
            relative = source.relative_to(root).as_posix()
            if prefix + relative not in names:
                raise ValueError(f'Source distribution omits Rust source {relative}')
        with tempfile.TemporaryDirectory(prefix='inference-sdist-contract-') as directory:
            with tarfile.open(path) as archive:
                archive.extractall(directory, filter='data')
            roots = list(Path(directory).iterdir())
            if len(roots) != 1:
                raise ValueError('Expected one source archive root')
            subprocess.run(['cargo', 'metadata', '--locked', '--format-version', '1',
                            '--manifest-path', 'bindings/python/Cargo.toml',
                            '--features', 'pyo3/extension-module'], cwd=roots[0],
                           stdout=subprocess.DEVNULL, check=True)
    for license_name in ['LICENSE-MIT', 'LICENSE-APACHE']:
        if not any(name.endswith('/' + license_name) for name in names):
            raise ValueError(f'Missing {license_name}')
    print(f'Checked {path.name}')

if __name__ == '__main__':
    for argument in sys.argv[1:]:
        check(Path(argument))
