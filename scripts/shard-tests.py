"""Build the tests of Cargo once, and run each test program in exactly one shard.

Cargo starts test programs one after another. `record` takes the place of that start (it is a
Cargo `runner`): it notes the program, its arguments and its environment. `run` then starts the
programs of one shard, just as Cargo would have. `pack` and `unpack` move them to other machines
of the same kind, with all files at the same place, because tests contain absolute paths.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()
# Tests that wait for a few seconds at most, or that measure memory. No other program runs beside them.
ALONE = {'cli_allocator', 'cli_line_codec', 'cli_memory', 'cli_streams', 'engine_runs'}
# Seconds of a test program that is not in test-weights.json.
DEFAULT_WEIGHT = 3
# What Cargo sets for a test, and what the setup of the toolchain sets. Nothing else is written
# down, because a record can become an artifact and the environment of a job can hold a token.
ENVIRONMENT = re.compile(r'CARGO|CARGO_(?!.*TOKEN).*|OUT_DIR|RUSTUP_TOOLCHAIN|RUST_BACKTRACE|'
                         r'LD_LIBRARY_PATH|DYLD_(FALLBACK_)?LIBRARY_PATH')
RESULT = re.compile(r'^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; '
                    r'(\d+) measured; (\d+) filtered out', re.MULTILINE)


def target_name(program):
    """The name of a test target: the file name without the hash of Cargo."""
    return re.sub(r'-[0-9a-f]{16}$', '', re.sub(r'\.exe$', '', Path(program).name))


def is_documentation_example(program):
    """Whether rustdoc made this program, as `rustdoctest<random>/rust_out` in a temporary folder."""
    program = Path(program)
    return program.stem == 'rust_out' and program.parent.name.startswith('rustdoctest')


def digest(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def link(source, destination):
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.unlink(missing_ok=True)
    os.link(source, destination)


def count_tests(program, environment=None):
    listed = subprocess.run([str(program), '--list', '--format', 'terse'], env=environment,
                            capture_output=True, text=True, encoding='utf-8', check=True)
    return sum(line.endswith(': test') for line in listed.stdout.splitlines())


class Store:
    """The records of test programs, and on request the files that they need."""

    def __init__(self, directory):
        self.directory = Path(directory)
        self.records = self.directory / 'records'
        self.files = self.directory / 'files'
        self.source = self.directory / 'source'

    def add(self, command, keep):
        program = Path(command[0]).resolve()
        environment = {name: value for name, value in os.environ.items() if ENVIRONMENT.fullmatch(name)}
        if os.name == 'nt':
            environment['PATH'] = os.environ['PATH']
        record = {'name': target_name(program), 'program': str(program), 'arguments': command[1:],
                  'directory': os.getcwd(), 'environment': environment,
                  'tests': count_tests(program), 'files': {}}
        self.records.mkdir(parents=True, exist_ok=True)
        if keep:
            record['files'] = self.keep(program)
            if not self.source.exists():
                shutil.copytree(record['directory'], self.source, symlinks=True)
        number = len(list(self.records.iterdir()))
        with (self.records / f'{number:05}.json').open('x', encoding='utf-8') as output:
            json.dump(record, output)

    def keep(self, program):
        """Keep the test program and the commands it starts, which a later build can replace.

        The commands are in the folder above `deps`. With a separate `build-dir`, newer versions of
        Cargo put a program in `build/<package>/<hash>/out` instead, far away from the commands.
        """
        if program.parent.name != 'deps':
            raise ValueError(f'Cannot find the commands that {program} starts: it is not in a folder `deps`, '
                             'so Cargo has another layout of its build folder. Change `keep` and `place`.')
        commands = [path for path in program.parent.parent.iterdir()
                    if path.is_file() and os.access(path, os.X_OK)]
        kept = {}
        for path in [program, *commands]:
            name = f'{path.name}.{digest(path)[:16]}'
            if not (self.files / name).exists():
                link(path, self.files / name)
            kept[str(path)] = name
        return kept

    def load(self):
        paths = sorted(self.records.glob('*.json')) if self.records.is_dir() else []
        if not paths:
            raise ValueError(f'No recorded tests in {self.directory}')
        return [json.loads(path.read_text(encoding='utf-8')) for path in paths]


def partition(records, shards, weights):
    """Give every record to exactly one shard, longest first to the shard with the least work.

    Every machine that has the same records gets the same division.
    """
    def weight(record):
        return weights.get(record['name'], DEFAULT_WEIGHT) if record['tests'] else 0.1

    order = sorted(range(len(records)), key=lambda number: (-weight(records[number]), number))
    work = [0.0] * shards
    parts = [[] for _ in range(shards)]
    for number in order:
        least = work.index(min(work))
        parts[least].append(number)
        work[least] += weight(records[number])
    parts = [sorted(part) for part in parts]
    if sorted(number for part in parts for number in part) != list(range(len(records))):
        raise ValueError('The shards do not have every test program exactly once')
    return parts


def read_weights():
    return json.loads((ROOT / 'scripts/test-weights.json').read_text(encoding='utf-8'))


class Finished:
    """One test program that ended."""

    def __init__(self, record, status, output, seconds, processor):
        self.record, self.status, self.output = record, status, output
        self.seconds, self.processor = seconds, processor
        results = [[result[0], *map(int, result[1:])] for result in RESULT.findall(output)]
        self.passed = sum(result[1] for result in results)
        self.ignored = sum(result[3] for result in results)
        complete = (len(results) == 1 and results[0][0] == 'ok' and results[0][2] == 0
                    and self.passed + self.ignored == record['tests'])
        self.succeeded = status == 0 and complete

    def line(self):
        used = '' if self.processor is None else f', {self.processor:.1f} s processor time'
        state = 'ok' if self.succeeded else f'FAILED (status {self.status}, {self.record["tests"]} tests expected)'
        return (f'{self.record["name"]}: {state}, {self.passed} passed, {self.ignored} ignored, '
                f'{self.seconds:.1f} s{used}')


def start(record):
    environment = {**os.environ, **record['environment']}
    with tempfile.TemporaryFile() as output:
        started = time.monotonic()
        process = subprocess.Popen([record['program'], *record['arguments']], cwd=record['directory'],
                                   env=environment, stdout=output, stderr=subprocess.STDOUT)
        if hasattr(os, 'wait4'):
            _, status, usage = os.wait4(process.pid, 0)
            process.returncode = os.waitstatus_to_exitcode(status)
            processor = usage.ru_utime + usage.ru_stime
        else:
            process.wait()
            processor = None
        seconds = time.monotonic() - started
        output.seek(0)
        text = output.read().decode('utf-8', 'replace').replace('\r\n', '\n')
    return Finished(record, process.returncode, text, seconds, processor)


def show(finished):
    if finished.succeeded:
        print(f'::group::{finished.line()}\n{finished.output}\n::endgroup::', flush=True)
    else:
        print(f'{finished.output}\n::error::{finished.line()}', flush=True)


def place(store, record):
    """Put the kept files of a record where they were built."""
    for path, name in record['files'].items():
        path, kept = Path(path), store.files / name
        if not (path.exists() and path.samefile(kept)):
            link(kept, path)
    if record['files']:
        (Path(record['program']).parents[2] / 'tmp').mkdir(exist_ok=True)


def run(store, shard, shards, jobs):
    records = store.load()
    chosen = [records[number] for number in partition(records, shards, read_weights())[shard - 1]]
    if store.source.exists():
        # The programs must find their package at the place where they were compiled.
        shutil.copytree(store.source, chosen[0]['directory'], symlinks=True)
    names = hashlib.sha256(json.dumps([[r['name'], r['tests']] for r in records]).encode()).hexdigest()[:16]
    print(f'Shard {shard} of {shards}: {len(chosen)} of {len(records)} test programs, '
          f'{sum(r["tests"] for r in chosen)} of {sum(r["tests"] for r in records)} tests '
          f'(list {names})', flush=True)
    finished = []
    # Programs that use the same commands at the same place can run together.
    groups = {}
    for record in chosen:
        commands = {path: name for path, name in record['files'].items() if path != record['program']}
        groups.setdefault(json.dumps(commands, sort_keys=True), []).append(record)
    began = time.monotonic()
    for group in groups.values():
        for record in group:
            place(store, record)
        alone = [record for record in group if record['name'] in ALONE]
        together = [record for record in group if record['name'] not in ALONE]
        weights = read_weights()
        together.sort(key=lambda record: -weights.get(record['name'], DEFAULT_WEIGHT))
        for part, workers in ((alone, 1), (together, jobs)):
            with ThreadPoolExecutor(workers) as pool:
                for result in pool.map(start, part):
                    finished.append(result)
                    show(result)
    seconds = time.monotonic() - began
    failed = [result for result in finished if not result.succeeded]
    processor = [result.processor for result in finished if result.processor is not None]
    print(f'Total of shard {shard} of {shards}: {len(finished)} test programs, '
          f'{sum(r.passed for r in finished)} passed, {sum(r.ignored for r in finished)} ignored, '
          f'{len(failed)} programs failed, {seconds:.0f} s, {sum(processor):.0f} s processor time')
    for result in failed:
        print(result.line())
    return not failed and len(finished) == len(chosen)


def pack(store, shards, output):
    """Write one archive for each shard, with only the files that it needs."""
    records = store.load()
    output.mkdir(parents=True)
    for number, part in enumerate(partition(records, shards, read_weights()), 1):
        names = sorted({name for index in part for name in records[index]['files'].values()})
        if not names:
            raise ValueError('The recorded tests were not kept')
        members = ['records', 'source', *(f'files/{name}' for name in names)]
        archive = output / f'shard-{number}.tar.zst'
        # Test programs share most of their code. A long window finds it.
        subprocess.run(['tar', '--create', '--file', str(archive), '--directory', str(store.directory),
                        '--use-compress-program', 'zstd -T0 -3 --long=30', *members], check=True)
        size = sum((store.files / name).stat().st_size for name in names)
        print(f'{archive.name}: {len(part)} test programs, {size >> 20} MiB, {archive.stat().st_size >> 20} MiB packed')


def unpack(store, archive):
    store.directory.mkdir(parents=True)
    subprocess.run(['tar', '--extract', '--file', str(archive), '--directory', str(store.directory),
                    '--use-compress-program', 'zstd -d --long=30'], check=True)


def build(store, command):
    """Run a Cargo command that records its test programs."""
    host = subprocess.check_output(['rustc', '-vV'], text=True).split('host: ')[1].splitlines()[0]
    runner = 'CARGO_TARGET_' + host.upper().replace('-', '_') + '_RUNNER'
    parts = [sys.executable, str(SCRIPT), 'record']
    if any(re.search(r'\s', part) for part in parts):
        raise ValueError('Cargo cannot start a runner with a space in its path')
    environment = {**os.environ, runner: ' '.join(parts), 'TEST_SHARDS': str(store.directory.resolve())}
    return subprocess.run(command, env=environment).returncode


def record(command):
    if is_documentation_example(command[0]):
        # rustdoc deletes it, so it runs now.
        return subprocess.run(command).returncode
    Store(os.environ['TEST_SHARDS']).add(command, os.environ.get('TEST_SHARDS_KEEP') == 'true')
    return 0


def main():
    if sys.argv[1:2] == ['record']:
        return record(sys.argv[2:])
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--store', type=Path, required=True)
    commands = parser.add_subparsers(dest='command', required=True)
    building = commands.add_parser('build')
    building.add_argument('cargo', nargs=argparse.REMAINDER)
    packing = commands.add_parser('pack')
    packing.add_argument('--shards', type=int, required=True)
    packing.add_argument('--output', type=Path, required=True)
    unpacking = commands.add_parser('unpack')
    unpacking.add_argument('archive', type=Path)
    running = commands.add_parser('run')
    running.add_argument('--shard', type=int, required=True)
    running.add_argument('--shards', type=int, required=True)
    running.add_argument('--jobs', type=int, default=1)
    options = parser.parse_args()
    store = Store(options.store)
    if options.command == 'build':
        return build(store, options.cargo)
    if options.command == 'pack':
        pack(store, options.shards, options.output)
    elif options.command == 'unpack':
        unpack(store, options.archive)
    else:
        if not 1 <= options.shard <= options.shards or options.jobs < 1:
            parser.error('Expected a shard from 1 to the number of shards, and at least one job')
        return 0 if run(store, options.shard, options.shards, options.jobs) else 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
