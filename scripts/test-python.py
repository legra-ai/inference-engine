"""Test installed native packages; import errors must fail the test run."""
import unittest
import subprocess
import sys
import tempfile
import os
import signal
import threading
from pathlib import Path
from importlib.metadata import distribution
import inference_engine as engine

class NativeTests(unittest.TestCase):
    def test_shared_profile_compiles(self):
        self.assertIn('rdfs-core', engine.profiles())
        result = engine.compile_profile('rdfs-core')
        self.assertEqual(len(result['program']['rules']), 14)
        self.assertTrue(result['exclusions'])

    def test_rule_sets_and_the_default(self):
        self.assertEqual(engine.default_rule_sets(), ['rdfs', 'owl-relational', 'owl-equality', 'owl-consistency', 'owl-lists'])
        for name in ('rdfs', 'rdfs-core', 'owl-relational', 'owl-equality', 'owl-consistency', 'owl-lists'):
            self.assertIn(name, engine.rule_sets())
        self.assertIn('owl2-rl', engine.rule_sets())
        self.assertNotIn('owl-horst', engine.rule_sets())

    def test_native_cli_infers_from_an_installed_package(self):
        commands = {entry.name: entry.value for entry in distribution('inference-engine').entry_points if entry.group == 'console_scripts'}
        self.assertEqual(commands['inference-engine'], 'inference_engine.__main__:main')
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'input.ttl'
            path.write_text('<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> .\\n<urn:Fido> a <urn:Dog> .'.replace('\\n', '\n'))
            result = subprocess.run([sys.executable, '-m', 'inference_engine', '--rules', 'rdfs-subclass', str(path)], capture_output=True, text=True, check=True, cwd=directory)
            self.assertIn('<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> .', result.stdout)

    @unittest.skipIf(os.name == 'nt', 'POSIX SIGINT delivery; Windows console signals differ')
    def test_console_interrupt_does_not_wait_for_native_stdin_eof(self):
        with tempfile.TemporaryDirectory() as directory:
            process = subprocess.Popen([sys.executable, '-m', 'inference_engine', '--rules', 'rdfs-subclass', '--input-format', 'nt', '--scratch-dir', directory, '-'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=directory)
            watchdog = threading.Timer(10, process.kill)
            watchdog.start()
            try:
                # An assertion comes out while the input is still open.
                process.stdin.write(b'<urn:s> <urn:p> <urn:o> .\n')
                process.stdin.flush()
                self.assertIn(b'<urn:s> <urn:p> <urn:o>', process.stdout.readline())
                process.send_signal(signal.SIGINT)
                process.wait(timeout=3)
                self.assertNotEqual(process.returncode, 0)
                self.assertEqual(list(Path(directory).iterdir()), [])
            finally:
                watchdog.cancel()
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=3)
                process.stdin.close()
                process.stdout.close()
                process.stderr.close()

    def test_native_cli_accepts_a_bare_unix_pipe(self):
        for arguments in [[], ['--buffer-output']]:
            result = subprocess.run([sys.executable, '-m', 'inference_engine', *arguments],
                input='<urn:s> <urn:p> "literal" .\n', capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('<urn:s> <urn:p> "literal" .', result.stdout)
            self.assertIn('rules=rdfs,owl-relational,owl-equality,owl-consistency,owl-lists;', result.stderr)

    def test_rdfs_closure_profile(self):
        self.assertIn('rdfs', engine.profiles())
        result = engine.compile_profile('rdfs')
        self.assertEqual(len(result['program']['rules']), 71)
        for text, options, status in [('300', [], 0), ('300', ['--strict'], 1), ('30', ['--strict'], 0)]:
            result = subprocess.run([sys.executable, '-m', 'inference_engine', *options],
                input=f'<urn:s> <urn:p> "{text}"^^<http://www.w3.org/2001/XMLSchema#byte> .\n', capture_output=True, text=True, timeout=30)
            self.assertEqual(result.returncode, status, result.stderr)
            self.assertEqual('1 data quality findings' in result.stderr, text == '300' and status == 0)
            self.assertEqual('shacl#ValidationReport' in result.stdout, status == 0)
            self.assertEqual('shacl#ValidationResult' in result.stdout, text == '300' and status == 0)

    def test_paths_are_recorded_only_when_asked_for(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'input.ttl'
            path.write_text('<urn:a> <urn:p> <urn:b> .\n')
            folder = str(path.resolve().parent)
            outputs = {}
            for option in [[], ['--record-paths=hash'], ['--record-paths']]:
                result = subprocess.run([sys.executable, '-m', 'inference_engine', '--rules', 'rdfs-core', *option, str(path)], capture_output=True, text=True, check=True, cwd=directory)
                outputs[tuple(option)] = result.stdout
            self.assertNotIn(folder, outputs[()])
            self.assertNotIn('prov#atLocation', outputs[()])
            self.assertNotIn(folder, outputs[('--record-paths=hash',)])
            self.assertIn('prov#atLocation> <urn:uuid:', outputs[('--record-paths=hash',)])
            self.assertIn('prov#atLocation> <file://', outputs[('--record-paths',)])
            result = subprocess.run([sys.executable, '-m', 'inference_engine', '--record-paths=partial', str(path)], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)

    def test_owl2_rl_has_a_name_and_an_unsupported_profile_fails(self):
        profile = engine.compile_profile('owl2-rl')
        self.assertEqual(profile['preset'], 'owl2-rl')
        self.assertTrue(profile['exclusions'])
        with self.assertRaises(ValueError):
            engine.compile_profile('owl-horst')

if __name__ == '__main__':
    unittest.main()
