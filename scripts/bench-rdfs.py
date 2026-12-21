#!/usr/bin/env python3
"""Measure the command's RDFS closure over generated graphs of several sizes.

    cargo build --release --locked
    python3 scripts/bench-rdfs.py target/release/inference-engine 30000 300000

Each size runs several times. The table has the median time and the highest
memory and scratch use. Compare CPU time when other work shares the machine. Give
the command a budget with --memory, and choose the shape of the graph with --shape.
bench-fixed-memory.py measures under a limit that kills the process.

To use a graph with another tool, write it to a file:

    python3 scripts/bench-rdfs.py --generate 30000 > graph.nt
"""
from __future__ import annotations

import argparse
import os
import platform
import random
import re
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
XSD = 'http://www.w3.org/2001/XMLSchema#'
RDFS = 'http://www.w3.org/2000/01/rdf-schema#'
CLASSES = 40
PROPERTIES = 10


def write(out: TextIO, subject: str, predicate: str, value: str) -> None:
    out.write(f'<{subject}> <{predicate}> {value} .\n')


def generate_plain(triples: int, out: TextIO) -> None:
    """A binary tree of classes, properties with domains and ranges, and items.

    Every item has a type, one link to another item and a string of its own.
    """
    for number in range(1, CLASSES):
        write(out, f'{BASE}C{number}', f'{RDFS}subClassOf', f'<{BASE}C{(number - 1) // 2}>')
    for number in range(PROPERTIES):
        write(out, f'{BASE}p{number}', f'{RDFS}domain', f'<{BASE}C{number + 20}>')
        write(out, f'{BASE}p{number}', f'{RDFS}range', f'<{BASE}C{number + 30}>')
    items = triples // 3
    for number in range(items):
        item = f'{BASE}i{number}'
        write(out, item, f'{RDF}type', f'<{BASE}C{number % CLASSES}>')
        write(out, item, f'{BASE}p{number % PROPERTIES}', f'<{BASE}i{number * 7 % items}>')
        write(out, item, f'{BASE}label', f'"item {number}"')


def generate_varied(triples: int, out: TextIO) -> None:
    """A deep and uneven schema, and items that have long and unlike identifiers, a
    different number of properties each, and values of several datatypes.
    """
    vocabulary = 'https://vocabulary.example.gov/ontology/2024/'
    words = 'annual report regional office public works transport licence holder address'.split()
    pick = random.Random(7)
    classes = [f'{vocabulary}class/{pick.choice(words)}{n}' for n in range(240)]
    properties = [f'{vocabulary}property/has{pick.choice(words)}{n}' for n in range(120)]
    for number in range(1, len(classes)):
        # A chain, and then parents that are mostly near the front.
        parent = number - 1 if number < 14 else min(pick.randrange(number), pick.randrange(number))
        write(out, classes[number], f'{RDFS}subClassOf', f'<{classes[parent]}>')
    for number, name in enumerate(properties):
        if number % 2 and number > 1:
            write(out, name, f'{RDFS}subPropertyOf', f'<{properties[pick.randrange(number)]}>')
        if number % 3:
            write(out, name, f'{RDFS}domain', f'<{pick.choice(classes)}>')
        if number % 4 == 1:
            write(out, name, f'{RDFS}range', f'<{pick.choice(classes)}>')
    items = max(triples // 9, 1)

    def item(number: int) -> str:
        mixed = number * 0x9E3779B97F4A7C15 % 2 ** 64
        return f'https://data.example.gov/id/{words[mixed % 10]}/{mixed >> 32:08x}-{number:x}'

    def value(subject: int) -> str:
        kind = pick.randrange(10)
        if kind < 4:
            return f'<{item(pick.randrange(items))}>'
        if kind < 6:
            return f'"{" ".join(pick.choices(words, k=6 + pick.randrange(20)))}"'
        if kind == 6:
            return f'"20{pick.randrange(10, 25)}-0{pick.randrange(1, 10)}-11"^^<{XSD}date>'
        if kind == 7:
            return f'"{pick.randrange(100000)}.{pick.randrange(1, 10)}"^^<{XSD}decimal>'
        if kind == 8:
            return f'"{pick.randrange(5000)}"^^<{XSD}integer>'
        return f'"{words[subject % 10]} {subject}"@en'

    written = number = 0
    while written < triples:
        subject = item(number)
        write(out, subject, f'{RDF}type', f'<{pick.choice(classes)}>')
        count = 4 + pick.randrange(9)
        for _ in range(count):
            # A few properties are used far more than the others.
            used = properties[min(pick.randrange(120), pick.randrange(120))]
            write(out, subject, used, value(number))
        written += count + 1
        number += 1


def generate_long(triples: int, out: TextIO) -> None:
    """Items with a literal of some 20 kB each, and links between them in no order."""
    pick = random.Random(1)
    words = [f'{pick.getrandbits(40):x}' for _ in range(5000)]
    write(out, f'{BASE}link', f'{RDFS}range', f'<{BASE}Item>')
    items = triples // 2
    for number in range(items):
        text = ' '.join(pick.choices(words, k=1800))
        write(out, f'{BASE}i{number}', f'{BASE}text', f'"{text}"')
        write(out, f'{BASE}i{number}', f'{BASE}link', f'<{BASE}i{pick.randrange(items)}>')


SHAPES = {'plain': generate_plain, 'varied': generate_varied, 'long': generate_long}


class Run(NamedTuple):
    seconds: float
    cpu_seconds: float
    resident_mib: float
    scratch_mib: float
    triples: int


def measure(command: Path, options: list[str], graph: Path, directory: Path) -> Run:
    """Run the command once. It tells itself how large its scratch files were."""
    output = directory / 'closure.nq'
    errors = directory / 'errors.txt'
    arguments = [str(command), *options, str(graph), '-o', str(output),
                 '--scratch-dir', str(directory)]
    started = time.monotonic()
    with errors.open('wb') as stderr:
        process = subprocess.Popen(arguments, stderr=stderr)
        try:
            _, status, usage = os.wait4(process.pid, 0)
        except BaseException:
            process.kill()
            process.wait()
            raise
    seconds = time.monotonic() - started
    process.returncode = os.waitstatus_to_exitcode(status)
    text = errors.read_text()
    if process.returncode:
        raise SystemExit(f'the command failed with status {process.returncode}: {text}')
    scratch = re.search(r'scratch files took up to (\d+) MiB', text)
    # Linux reports kibibytes, macOS bytes.
    resident = usage.ru_maxrss * (1 if sys.platform == 'darwin' else 1024)
    with output.open('rb') as rows:
        triples = sum(1 for _ in rows)
    output.unlink()
    return Run(seconds, usage.ru_utime + usage.ru_stime, resident / 2 ** 20,
               float(scratch[1]) if scratch else 0, triples)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('command', type=Path, nargs='?', help='the inference-engine executable')
    parser.add_argument('sizes', type=int, nargs='*', help='input triples, about')
    parser.add_argument('--profile', default='rdfs')
    parser.add_argument('--runs', type=int, default=5)
    parser.add_argument('--shape', choices=SHAPES, default='plain')
    parser.add_argument('--memory', type=int, metavar='MIB', help='the budget of the command')
    parser.add_argument('--workers', type=int)
    parser.add_argument('--generate', type=int, metavar='TRIPLES', help='write a graph and stop')
    arguments = parser.parse_args()
    if arguments.generate is not None:
        SHAPES[arguments.shape](arguments.generate, sys.stdout)
        return
    if arguments.command is None or not arguments.sizes:
        parser.error('an executable and at least one size are required')
    command = Path(shutil.which(arguments.command) or parser.error('no such executable'))

    options = ['--no-metadata', '--profile', arguments.profile]
    for name in ('memory', 'workers'):
        if (value := getattr(arguments, name)) is not None:
            options += [{'memory': '--max-memory'}.get(name, f'--{name}'), str(value)]

    print(f'{platform.platform()}, {os.cpu_count()} CPUs, {arguments.runs} runs per size\n')
    print('| Input | Output | Time, median (range) | CPU time | Memory | Scratch | Load |')
    print('| ---: | ---: | ---: | ---: | ---: | ---: | ---: |')
    for size in arguments.sizes:
        with tempfile.TemporaryDirectory(prefix='bench-rdfs-') as name:
            directory = Path(name)
            graph = directory / 'graph.nt'
            with graph.open('w') as out:
                SHAPES[arguments.shape](size, out)
            with graph.open('rb') as rows:
                asserted = sum(1 for _ in rows)
            runs, loads = [], []
            for _ in range(arguments.runs):
                loads.append(os.getloadavg()[0])
                runs.append(measure(command.resolve(), options, graph, directory))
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
