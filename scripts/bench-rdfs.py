#!/usr/bin/env python3
"""Measure the command's RDFS closure over generated graphs of several sizes.

    cargo build --release --locked
    python3 scripts/bench-rdfs.py target/release/inference-engine 30000 300000

Each size runs several times. The table has the median time and the highest
memory and scratch use. Compare CPU time when other work shares the machine.

To use a graph with another tool, write it to a file:

    python3 scripts/bench-rdfs.py --generate 30000 > graph.nt
"""
import argparse
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import NamedTuple, TextIO

BASE = 'http://example.org/'
RDF = 'http://www.w3.org/1999/02/22-rdf-syntax-ns#'
RDFS = 'http://www.w3.org/2000/01/rdf-schema#'
CLASSES = 40
PROPERTIES = 10
# The defaults of the command protect against surprises, not against large input.
LIMITS = ('max-steps', 'max-inferred', 'max-input-bytes', 'max-document-bytes',
          'max-output-bytes', 'max-scratch-bytes')


def generate(triples: int, out: TextIO) -> None:
    """A binary tree of classes, properties with domains and ranges, and items.

    Every item has a type, one link to another item and a string of its own.
    """
    def write(subject: str, predicate: str, value: str) -> None:
        out.write(f'<{subject}> <{predicate}> {value} .\n')

    for number in range(1, CLASSES):
        write(f'{BASE}C{number}', f'{RDFS}subClassOf', f'<{BASE}C{(number - 1) // 2}>')
    for number in range(PROPERTIES):
        write(f'{BASE}p{number}', f'{RDFS}domain', f'<{BASE}C{number + 20}>')
        write(f'{BASE}p{number}', f'{RDFS}range', f'<{BASE}C{number + 30}>')
    items = triples // 3
    for number in range(items):
        item = f'{BASE}i{number}'
        write(item, f'{RDF}type', f'<{BASE}C{number % CLASSES}>')
        write(item, f'{BASE}p{number % PROPERTIES}', f'<{BASE}i{number * 7 % items}>')
        write(item, f'{BASE}label', f'"item {number}"')


class Run(NamedTuple):
    seconds: float
    cpu_seconds: float
    resident_mib: float
    scratch_mib: float
    triples: int


def scratch_bytes(directory: Path) -> int:
    total = 0
    for path in directory.rglob('*'):
        try:
            total += path.stat().st_size
        except FileNotFoundError:
            pass  # The command removed it in the meantime.
    return total


def measure(command: Path, profile: str, graph: Path, directory: Path) -> Run:
    """Run the command once and sample the size of its scratch files."""
    scratch = directory / 'scratch'
    scratch.mkdir()
    output = directory / 'closure.nq'
    arguments = [str(command), '--quiet', '--profile', profile, str(graph), '-o', str(output),
                 '--scratch-dir', str(scratch)]
    for limit in LIMITS:
        arguments += [f'--{limit}', str(10 ** 12)]
    started = time.monotonic()
    process = subprocess.Popen(arguments, stderr=subprocess.DEVNULL)
    peak = 0
    try:
        while True:
            done, status, usage = os.wait4(process.pid, os.WNOHANG)
            if done:
                break
            peak = max(peak, scratch_bytes(scratch))
            time.sleep(0.01)
    except BaseException:
        process.kill()
        process.wait()
        raise
    seconds = time.monotonic() - started
    process.returncode = os.waitstatus_to_exitcode(status)
    if process.returncode:
        raise SystemExit(f'the command failed with status {process.returncode}')
    # Linux reports kibibytes, macOS bytes.
    resident = usage.ru_maxrss * (1 if sys.platform == 'darwin' else 1024)
    with output.open('rb') as rows:
        triples = sum(1 for _ in rows)
    output.unlink()
    scratch.rmdir()
    return Run(seconds, usage.ru_utime + usage.ru_stime, resident / 2 ** 20, peak / 2 ** 20,
               triples)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('command', type=Path, nargs='?', help='the inference-engine executable')
    parser.add_argument('sizes', type=int, nargs='*', help='input triples, about')
    parser.add_argument('--profile', default='rdfs')
    parser.add_argument('--runs', type=int, default=5)
    parser.add_argument('--generate', type=int, metavar='TRIPLES', help='write a graph and stop')
    arguments = parser.parse_args()
    if arguments.generate is not None:
        generate(arguments.generate, sys.stdout)
        return
    if arguments.command is None or not arguments.sizes:
        parser.error('an executable and at least one size are required')
    command = Path(shutil.which(arguments.command) or parser.error('no such executable'))

    print(f'{platform.platform()}, {os.cpu_count()} CPUs, {arguments.runs} runs per size\n')
    print('| Input | Output | Time, median (range) | CPU time | Memory | Scratch | Load |')
    print('| ---: | ---: | ---: | ---: | ---: | ---: | ---: |')
    for size in arguments.sizes:
        with tempfile.TemporaryDirectory(prefix='bench-rdfs-') as name:
            directory = Path(name)
            graph = directory / 'graph.nt'
            with graph.open('w') as out:
                generate(size, out)
            with graph.open('rb') as rows:
                asserted = sum(1 for _ in rows)
            runs, loads = [], []
            for _ in range(arguments.runs):
                loads.append(os.getloadavg()[0])
                runs.append(measure(command.resolve(), arguments.profile, graph, directory))
        times = [run.seconds for run in runs]
        [triples] = {run.triples for run in runs}
        print(f'| {asserted:,} | {triples:,} '
              f'| {statistics.median(times):.2f} s ({min(times):.2f}–{max(times):.2f}) '
              f'| {statistics.median(run.cpu_seconds for run in runs):.2f} s '
              f'| {max(run.resident_mib for run in runs):.0f} MiB '
              f'| {max(run.scratch_mib for run in runs):.0f} MiB '
              f'| {min(loads):.0f}–{max(loads):.0f} |', flush=True)


if __name__ == '__main__':
    main()
