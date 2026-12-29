"""Publication requires all native artifacts and stable patch releases."""
from pathlib import Path
import re
import unittest
import shlex

ROOT = Path(__file__).resolve().parents[1]


def jobs():
    """The text of each job in the pipeline."""
    workflow = (ROOT / '.github/workflows/ci.yml').read_text().split('\njobs:\n')[1]
    parts = re.split(r'^  ([a-z-]+):\n', workflow, flags=re.MULTILINE)[1:]
    return dict(zip(parts[::2], parts[1::2]))


def needs(job):
    names = re.search(r'^    needs: (.*)$', job, re.MULTILINE)
    return set(re.findall(r'[a-z-]+', names[1])) if names else set()


class WorkflowTests(unittest.TestCase):
    def test_dependabot_uses_only_the_completed_ci_merger(self):
        workflows = ROOT / '.github/workflows'
        self.assertFalse(
            (workflows / 'dependabot-auto-merge.yml').exists(),
            'Dependabot must have exactly one tested-head merger',
        )
        merger = (workflows / 'dependabot-merge.yml').read_text()
        self.assertIn('workflow_run:', merger)
        self.assertIn('merge-tested-dependabot@', merger)

    def test_native_build_tool_uses_the_source_archive_backend_pin(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text()
        self.assertIn('maturin-version: ${{ steps.backend.outputs.version }}', workflow)
        self.assertIn("['build-system']['requires']", workflow)

    def test_one_pipeline_binds_all_jobs_to_the_tested_revision(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text()
        self.assertIn("version: ${{ steps.manifest.outputs.version }}", workflow)
        self.assertIn("needs: [prepare, verify, sdist, native]", workflow)
        self.assertIn("needs: [prepare, test]", workflow)
        self.assertIn("needs.prepare.outputs.revision", workflow)
        self.assertIn("--tag latest", workflow)
        self.assertEqual(workflow.count("release-bump: patch"), 2)
        self.assertIn("prerelease: false", workflow)
        self.assertIn("--draft=false --prerelease=false", workflow)
        self.assertIn("publish-tested-crate@", workflow)
        self.assertIn("gh-action-pypi-publish@", workflow)
        self.assertNotIn('--skip-existing', workflow)
        self.assertNotIn('--clobber', workflow)
        for target in ['ubuntu-24.04-arm', 'macos-15', 'windows-latest']:
            self.assertIn(target, workflow)

    def test_a_release_needs_the_success_of_every_job(self):
        found = jobs()
        self.assertEqual(needs(found['verify']),
                         {'prepare', 'lint', 'package-build', 'package-tests', 'native-tests'})
        self.assertEqual(needs(found['publish']), {'prepare', 'test'})
        gates = {name: found[name] for name in ('verify', 'test')}
        for gate in gates.values():
            # A skipped job would count as a success for branch protection.
            self.assertIn('    if: always()\n', gate)
            self.assertIn("if value['result'] != 'success'", gate)
        required = set().union(*map(needs, gates.values()))
        before = {'plan', 'approve-release'}
        self.assertEqual(set(found) - before - set(gates) - {'publish'}, required - {'verify'})
        for name, job in found.items():
            self.assertNotIn('continue-on-error', job, name)
            if name not in gates and name != 'publish':
                self.assertNotRegex(job, r'(?m)^    if:', name)

    def test_every_shard_of_the_tests_runs(self):
        found = jobs()
        for name in ('package-tests', 'native-tests'):
            shards = re.search(r'shard: \[(.*)\]', found[name])[1].split(', ')
            count = re.search(r'run --shard \$\{\{ matrix\.shard \}\} --shards (\d+)', found[name])[1]
            self.assertEqual(shards, [str(number + 1) for number in range(int(count))], name)
        built = found['package-build']
        packed = re.search(r'pack --shards (\d+)', built)[1]
        self.assertEqual(re.findall(r'name: package-tests-(\d+)', built),
                         [str(number + 1) for number in range(int(packed))])
        self.assertIn(f'--shards {packed} ', found['package-tests'])

    def test_each_platform_runs_the_tests_of_the_workspace(self):
        found = jobs()
        build = 'build cargo test --locked --workspace --lib --bins --tests --examples'
        for name in ('native', 'native-tests'):
            self.assertEqual(found[name].count(build), 1, name)
            self.assertEqual(found[name].count('cargo test --locked --workspace --doc'), 1, name)
        platforms = re.search(r'os: \[(.*)\]', found['native-tests'])[1].split(', ')
        self.assertEqual(platforms, ['ubuntu-24.04', 'ubuntu-24.04-arm', 'windows-latest'])
        self.assertIn('run --shard 1 --shards 1', found['native'])
        self.assertEqual(found['native'].count("if: runner.os == 'macOS'"), 3)

    def test_registries_upload_before_visibility_wait_and_native_archives_gate_release(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text()
        self.assertLess(workflow.index('uses: pypa/gh-action-pypi-publish@'), workflow.index('registry: npm'))
        self.assertIn('scripts/test-standalone.py', workflow)
        self.assertIn('before-script-linux:', workflow)
        self.assertIn('scripts/standalone.py build', workflow)
        self.assertIn('release-formula', workflow)
        self.assertIn('scripts/standalone.py upload', workflow)

    def test_native_disk_contract_includes_graph_inspection(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text()
        commands = [line.strip().removeprefix('run: ') for line in workflow.splitlines()
                    if line.strip().startswith('run: cargo test --locked --features oxigraph-disk-tests ')]
        self.assertEqual(len(commands), 1, 'Use the existing native disk test command')
        arguments = shlex.split(commands[0])
        targets = {arguments[index + 1] for index, argument in enumerate(arguments)
                   if argument == '--test'}
        self.assertLessEqual({'schema_free_ground_disk', 'ordinary_schema_disk',
                              'ordinary_consistency_disk', 'graph_analysis_disk'}, targets)

    def test_intel_macos_is_not_built(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text()
        for removed in ['macos-15-intel', 'x86_64-apple-darwin']:
            self.assertNotIn(removed, workflow)

if __name__ == '__main__':
    unittest.main()
