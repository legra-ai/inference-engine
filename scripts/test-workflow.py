"""Publication requires all native artifacts and stable patch releases."""
from pathlib import Path
import unittest
import shlex

ROOT = Path(__file__).resolve().parents[1]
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
