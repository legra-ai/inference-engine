"""Every test program must run in exactly one shard, and a shard must not hide a failure."""
import contextlib
import io
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('shard-tests.py')
SHARDS = runpy.run_path(str(SCRIPT))
HASH = '0123456789abcdef'
PROGRAM = '''#!{python}
import pathlib, subprocess, sys
names = {names!r}
if '--list' in sys.argv:
    print(''.join(name + ': test\\n' for name in names))
    sys.exit(0)
assert sys.argv[1:] == ['--test-threads=1'], sys.argv
assert pathlib.Path('Cargo.toml').read_text() == 'package'
said = subprocess.check_output([{command!r}], text=True).strip()
assert said == {expected!r}, said
print('running it')
{end}
'''


class Package:
    """A package with test programs, as Cargo leaves it."""

    def __init__(self, root):
        self.root = Path(root)
        self.source = self.root / 'package'
        self.deps = self.root / 'target/debug/deps'
        self.command = self.root / 'target/debug/inference-engine'
        self.store = self.root / 'store'
        self.source.mkdir(parents=True)
        self.deps.mkdir(parents=True)
        (self.source / 'Cargo.toml').write_text('package')

    def write(self, path, text):
        # Cargo does not change a program in place either.
        path.unlink(missing_ok=True)
        path.write_text(text)
        path.chmod(0o755)

    def set_command(self, says):
        self.write(self.command, f'#!/bin/sh\necho {says}\n')

    def record(self, name, says, tests=1, end=None, keep=True):
        program = self.deps / f'{name}-{HASH}'
        end = end or (f"print('test result: ok. {tests} passed; 0 failed; 0 ignored; 0 measured; "
                      "0 filtered out; finished in 0.01s')")
        self.write(program, PROGRAM.format(python=sys.executable, names=[f't{n}' for n in range(tests)],
                                           command=str(self.command), expected=says, end=end))
        environment = {**os.environ, 'TEST_SHARDS': str(self.store), 'TEST_SHARDS_KEEP': str(keep).lower(),
                       'CARGO_REGISTRY_TOKEN': 'secret', 'CARGO_PKG_NAME': 'package'}
        subprocess.run([sys.executable, str(SCRIPT), 'record', str(program), '--test-threads=1'],
                       cwd=self.source, env=environment, check=True)

    def run(self, shard, shards, jobs=1, store=None):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            succeeded = SHARDS['run'](SHARDS['Store'](store or self.store), shard, shards, jobs)
        return succeeded, output.getvalue()


class ShardTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.package = Package(Path(directory.name).resolve())

    def test_every_program_is_in_exactly_one_shard(self):
        records = [{'name': f'target_{number}', 'tests': number % 3} for number in range(50)]
        weights = {'target_1': 300, 'target_4': 100, 'removed_target': 9}
        for shards in range(1, 8):
            parts = SHARDS['partition'](records, shards, weights)
            self.assertEqual(sorted(sum(parts, [])), list(range(50)))
            self.assertEqual(parts, SHARDS['partition'](records, shards, weights))

    def test_a_program_without_tests_does_not_count_as_work(self):
        records = [{'name': 'inference_engine', 'tests': tests} for tests in (5, 0, 5)]
        parts = SHARDS['partition'](records, 2, {'inference_engine': 300})
        self.assertNotIn([0, 2], [[n for n in part if n != 1] for part in parts])

    def test_names_have_no_hash(self):
        self.assertEqual(SHARDS['target_name'](f'/a/deps/cli_check-{HASH}.exe'), 'cli_check')
        self.assertEqual(SHARDS['target_name'](f'/a/deps/cli_check-{HASH}'), 'cli_check')

    def test_the_measuring_programs_exist(self):
        for name in SHARDS['ALONE']:
            self.assertTrue((SCRIPT.parents[1] / f'tests/{name}.rs').is_file(), name)

    def test_records_hold_no_token(self):
        self.package.set_command('one')
        self.package.record('first', 'one')
        text = next((self.package.store / 'records').iterdir()).read_text()
        self.assertNotIn('secret', text)
        self.assertEqual(json.loads(text)['environment']['CARGO_PKG_NAME'], 'package')

    def test_programs_run_in_place_with_several_jobs(self):
        self.package.set_command('one')
        for name in ('first', 'second', 'third', 'cli_memory'):
            self.package.record(name, 'one', keep=False)
        totals = [self.package.run(shard, 2, jobs=2) for shard in (1, 2)]
        self.assertTrue(all(succeeded for succeeded, _ in totals), totals)
        self.assertEqual(sum(output.count('running it') for _, output in totals), 4)

    @unittest.skipUnless(shutil.which('zstd'), 'zstd packs the archives')
    def test_another_machine_uses_the_command_of_each_build(self):
        self.package.set_command('one')
        self.package.record('first', 'one')
        self.package.record('second', 'one')
        self.package.set_command('two')
        self.package.record('third', 'two')
        archives = self.package.root / 'archives'
        SHARDS['pack'](SHARDS['Store'](self.package.store), 2, archives)
        ran = 0
        for shard in (1, 2):
            shutil.rmtree(self.package.source)
            shutil.rmtree(self.package.root / 'target')
            store = self.package.root / f'unpacked-{shard}'
            SHARDS['unpack'](SHARDS['Store'](store), archives / f'shard-{shard}.tar.zst')
            succeeded, output = self.package.run(shard, 2, store=store)
            self.assertTrue(succeeded, output)
            ran += output.count('running it')
        self.assertEqual(ran, 3)

    def test_failures_are_failures(self):
        self.package.set_command('one')
        counted = "print('test result: ok. {} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;')"
        for name, end in {'status': counted.format(2) + '; sys.exit(101)',
                          'silent': 'pass',
                          'fewer': counted.format(1),
                          'failed': counted.format(2).replace('ok.', 'FAILED.')}.items():
            with self.subTest(name):
                shutil.rmtree(self.package.store, ignore_errors=True)
                self.package.record(name, 'one', tests=2, end=end, keep=False)
                succeeded, output = self.package.run(1, 1)
                self.assertFalse(succeeded, output)
                self.assertIn(f'::error::{name}: FAILED', output)

    def test_nothing_recorded_is_an_error(self):
        with self.assertRaisesRegex(ValueError, 'No recorded tests'):
            self.package.run(1, 1)

    def record_status(self, program, keep):
        environment = {**os.environ, 'TEST_SHARDS': str(self.package.store), 'TEST_SHARDS_KEEP': keep}
        return subprocess.run([sys.executable, str(SCRIPT), 'record', str(program), '--test-threads=1'],
                              cwd=self.package.source, env=environment, capture_output=True, text=True)

    def test_examples_in_the_documentation_run_at_once(self):
        program = self.package.root / 'rustdoctestAb12Cd/rust_out'
        program.parent.mkdir()
        self.package.write(program, '#!/bin/sh\nexit 7\n')
        self.assertEqual(self.record_status(program, 'true').returncode, 7)
        self.assertFalse(self.package.store.exists())

    def test_the_newer_layout_of_cargo_is_no_example(self):
        self.package.set_command('one')
        self.package.deps = self.package.root / f'build/inference-engine/{HASH}/out'
        self.package.deps.mkdir(parents=True)
        self.package.record('first', 'one', keep=False)
        succeeded, output = self.package.run(1, 1)
        self.assertTrue(succeeded, output)
        self.assertIn('running it', output)
        # The commands for another machine are not where they were, so that is an error.
        kept = self.record_status(self.package.deps / f'first-{HASH}', 'true')
        self.assertNotEqual(kept.returncode, 0)
        self.assertIn('another layout of its build folder', kept.stderr)


if __name__ == '__main__':
    unittest.main()
