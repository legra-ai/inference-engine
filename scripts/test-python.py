"""Test installed native packages; import errors must fail the test run."""
import unittest
import subprocess
import sys
import tempfile
from pathlib import Path
from importlib.metadata import distribution
import inference_engine as engine

class NativeTests(unittest.TestCase):
    def test_shared_profile_compiles(self):
        self.assertIn('rdfs-core', engine.profiles())
        result = engine.compile_profile('rdfs-core')
        self.assertEqual(len(result['program']['rules']), 14)
        self.assertTrue(result['exclusions'])

    def test_native_cli_infers_from_an_installed_package(self):
        commands = {entry.name: entry.value for entry in distribution('inference-engine').entry_points if entry.group == 'console_scripts'}
        self.assertEqual(commands['inference-engine'], 'inference_engine.__main__:main')
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'input.ttl'
            path.write_text('<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> .\\n<urn:Fido> a <urn:Dog> .'.replace('\\n', '\n'))
            result = subprocess.run([sys.executable, '-m', 'inference_engine', '--profile', 'rdfs-subclass', str(path)], capture_output=True, text=True, check=True, cwd=directory)
            self.assertIn('<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> .', result.stdout)

    def test_full_unsupported_profile_fails(self):
        with self.assertRaises(ValueError):
            engine.compile_profile('owl2-rl')

if __name__ == '__main__':
    unittest.main()
