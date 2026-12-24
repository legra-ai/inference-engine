"""Regression tests for release identity, complete archives and retry verification."""
import hashlib
import importlib.util
import io
import json
import subprocess
import tarfile
from pathlib import Path
import tempfile
import tomllib
import unittest
import zipfile
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), ROOT / 'scripts' / f'{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

class ReleaseTests(unittest.TestCase):
    def test_generated_documentation_and_python_caches_stay_out_of_crates(self):
        include = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['include']
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'src').mkdir()
            (root / 'src/lib.rs').write_text('')
            (root / 'Cargo.toml').write_text(
                '[package]\nname = "publication-probe"\nversion = "0.0.0"\n'
                'description = "archive selection probe"\nlicense = "MIT OR Apache-2.0"\n'
                'include = ' + json.dumps(include) + '\n')
            files = ('LICENSE-MIT', 'LICENSE-APACHE', 'README.md',
                     'output/grapharch/site/licenses/LICENSE-MIT/index.html',
                     'output/grapharch/site/README.md',
                     'tests/public_api.rs', 'tests/__pycache__/publication.pyc')
            for name in files:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('archive selection fixture')
            included = set(subprocess.check_output(
                ['cargo', 'package', '--list', '--locked'], cwd=root, text=True
            ).splitlines())
            self.assertLessEqual({'LICENSE-MIT', 'LICENSE-APACHE',
                                  'README.md', 'tests/public_api.rs'}, included)
            self.assertFalse(any(name.startswith('output/') for name in included), included)
            self.assertFalse(any('__pycache__' in name for name in included), included)

    def test_cargo_archive_keeps_both_rdfs_and_shacl_contracts(self):
        listing = subprocess.check_output(
            ['cargo', 'package', '--list', '--locked'], cwd=ROOT, text=True)
        included = set(listing.splitlines())
        required = {'docs/install.md', 'docs/cli.md', 'src/main.rs', 'src/cli/mod.rs', 'docs/alpha-scope.md', 'docs/conformance.md', 'docs/rdfs-targets.md', 'docs/shacl12.md', 'docs/sparql-rl.md', 'docs/rdfs-ground.md',
                    'src/entailment/fragment/mod.rs',
                    'src/reasoning/target/grounding.rs', 'src/shacl12/controller.rs'}
        self.assertFalse(required - included, required - included)

    def test_python_source_archive_cannot_omit_a_library_module(self):
        packages = load('check-package')
        omitted = 'src/reasoning/target/grounding.rs'
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'inference_engine-0.1.2.tar.gz'
            files = {p.relative_to(ROOT).as_posix() for p in (ROOT / 'src').rglob('*.rs')}
            self.assertIn(omitted, files)
            files.remove(omitted)
            files.update(['bindings/python/src/lib.rs', 'tests/public_api.rs', 'build.rs',
                          'LICENSE-MIT', 'LICENSE-APACHE'])
            with tarfile.open(path, 'w:gz') as archive:
                for name in sorted(files):
                    payload = b'fixture'
                    member = tarfile.TarInfo('inference_engine-0.1.2/' + name)
                    member.size = len(payload)
                    archive.addfile(member, io.BytesIO(payload))
            with patch.object(packages.subprocess, 'run'):
                with self.assertRaisesRegex(ValueError, 'omits Rust source ' + omitted):
                    packages.check(path)

    def test_windows_checkout_preserves_pinned_w3c_fixture_bytes(self):
        for fixture in ('tests/fixtures/rdf12-semantics/manifest.ttl',
                        'tests/fixtures/shacl12-inference/same-order.ttl',
                        'tests/fixtures/sparql12-rl/syntax/syntax-data-01.srl',
                        'tests/fixtures/shacl-core/1.2/property/datatype-001.ttl'):
            with self.subTest(fixture=fixture):
                original = (ROOT / fixture).read_bytes()
                with tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    subprocess.run(['git', 'init', '--quiet'], cwd=root, check=True)
                    attributes = ROOT / '.gitattributes'
                    if attributes.exists():
                        (root / '.gitattributes').write_bytes(attributes.read_bytes())
                    blob = subprocess.check_output(['git', 'hash-object', '-w', '--stdin'],
                                                   cwd=root, input=original).decode().strip()
                    checkout = subprocess.check_output([
                        'git', '-c', 'core.autocrlf=true', 'cat-file', '--filters',
                        '--path=' + fixture, blob], cwd=root)
                    self.assertEqual(hashlib.sha256(checkout).digest(),
                                     hashlib.sha256(original).digest())

    def test_python_metadata_names_legal_owner(self):
        metadata = tomllib.loads((ROOT / "pyproject.toml").read_text())
        self.assertEqual(metadata["project"]["authors"],
                         [{"name": "DataRoad Inc, Delaware, USA, trading as Legra"}])

    def test_stable_versions_have_one_identity_across_registries(self):
        release = load('release-version')
        self.assertEqual(release.python_version('0.1.1'), '0.1.1')
        self.assertEqual(release.python_version('2.3.4'), '2.3.4')
        for invalid in ['0.1', '0.1.0-beta.1', '0.1.0-alpha.1', '0.1.01', '1.0.0+build']:
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                release.python_version(invalid)

    def test_python_wheel_must_match_the_cargo_release(self):
        version = load('release-version').version()
        with tempfile.TemporaryDirectory() as directory:
            wheel = Path(directory) / 'test.whl'
            for candidate in [version, '0.1.0a39', '0.0.0']:
                with zipfile.ZipFile(wheel, 'w') as archive:
                    archive.writestr('test.dist-info/METADATA', f'Name: inference-engine\nVersion: {candidate}\n')
                    for name in ['test.so', 'test.dist-info/licenses/LICENSE-MIT', 'test.dist-info/licenses/LICENSE-APACHE']:
                        archive.writestr(name, '')
                if candidate == version:
                    load('check-package').check(wheel)
                else:
                    with self.assertRaisesRegex(ValueError, 'differs from the Cargo release'):
                        load('check-package').check(wheel)

    def test_missing_platform_binary_cannot_be_published(self):
        packages = load('release-packages')
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(ValueError, 'inventory'):
                packages.inventory(Path(directory), '0.1.1')

    def test_intel_macos_is_not_a_release_target(self):
        packages = load('release-packages')
        self.assertNotIn('x86_64-apple-darwin', packages.TARGETS)
        self.assertIn('aarch64-apple-darwin', packages.TARGETS)
        wheels = ['manylinux_2_28_x86_64', 'manylinux_2_28_aarch64',
                  'macosx_11_0_arm64', 'win_amd64']
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'inference_engine-0.1.1.tar.gz').write_bytes(b'sdist')
            for tag in wheels:
                (root / f'inference_engine-0.1.1-cp311-abi3-{tag}.whl').write_bytes(b'w')
            self.assertEqual(len(packages.inventory(root, '0.1.1')), 5)
            (root / 'inference_engine-0.1.1-cp311-abi3-macosx_10_12_x86_64.whl').write_bytes(b'w')
            with self.assertRaisesRegex(ValueError, 'inventory'):
                packages.inventory(root, '0.1.1')

    def test_node_loader_rejects_intel_macos(self):
        self.assertNotIn('darwin-x64', (ROOT / 'index.cjs').read_text())

    def test_retry_rejects_wrong_archive_revision(self):
        packages = load('release-packages')
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / 'example.tgz'
            source.write_bytes(b'original')
            packages.write_bundle(root / 'bundle.zip', '0.1.1', 'a' * 40, [source])
            with self.assertRaisesRegex(ValueError, 'revision'):
                packages.read_bundle(root / 'bundle.zip', '0.1.1', 'b' * 40, root / 'out')

    def test_retry_rejects_published_npm_with_different_bytes(self):
        packages = load('release-packages')
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / 'example.tgz'
            archive.write_bytes(b'original')
            with patch.object(packages, 'registry_json', return_value={'dist': {'integrity': 'sha512-other'}}):
                with self.assertRaisesRegex(ValueError, 'identity'):
                    packages.npm_exists('0.1.1', archive)

    def test_final_python_visibility_check_waits_for_the_whole_original_inventory(self):
        packages = load('release-packages')
        original = Path('inference_engine-0.1.13.tar.gz')
        with patch.object(packages, 'missing_python', side_effect=[[original], []]) as check, patch.object(packages.time, 'sleep') as sleep:
            packages.await_python('0.1.13', [original])
        self.assertEqual(check.call_count, 2)
        sleep.assert_called_once_with(5)

    def test_python_identity_errors_are_never_treated_as_visibility_delays(self):
        packages = load('release-packages')
        with patch.object(packages, 'missing_python', side_effect=ValueError('identity differs')), patch.object(packages.time, 'sleep') as sleep:
            with self.assertRaisesRegex(ValueError, 'identity'):
                packages.await_python('0.1.13', [])
        sleep.assert_not_called()

    def test_python_visibility_budget_is_a_hard_error(self):
        packages = load('release-packages')
        original = Path('inference_engine-0.1.13.tar.gz')
        with patch.object(packages, 'missing_python', return_value=[original]), patch.object(packages.time, 'monotonic', side_effect=[0, 301]), patch.object(packages.time, 'sleep') as sleep:
            with self.assertRaisesRegex(TimeoutError, 'Missing Python release archives'):
                packages.await_python('0.1.13', [original])
        sleep.assert_not_called()

    def test_python_candidate_spelling_and_sdist_are_checked_on_retry(self):
        packages = load('release-packages')
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / 'inference_engine-0.1.1.tar.gz'
            archive.write_bytes(b'original')
            with patch.object(packages, 'registry_json', return_value={'urls': []}) as get:
                self.assertEqual(packages.missing_python('0.1.1', [archive]), [archive])
                self.assertTrue(get.call_args.args[0].endswith('/0.1.1/json'))

if __name__ == '__main__':
    unittest.main()
