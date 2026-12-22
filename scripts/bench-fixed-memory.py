#!/usr/bin/env python3
"""Close a generated graph in a container whose memory and processors are limited.

    python3 scripts/bench-fixed-memory.py 10000000 --memory 512m
    python3 scripts/bench-fixed-memory.py 1000000 --memory 256m --cpus 0.5 --no-scratch

It needs Docker and nothing else. By default it installs the published Python package;
--command runs a Linux executable instead. The graph is generated outside the
container and streamed into it, so that only the command counts. The kernel kills the
command if it takes more than the limit, and this script then fails.
"""
from __future__ import annotations

import argparse
import importlib.util
import io
import subprocess
import uuid
from pathlib import Path

IMAGE = 'python:3.13-slim-bookworm'
SHAPES_FILE = Path(__file__).with_name('bench-rdfs.py')

# Runs in the container: start the command and report what it used.
MEASURE = '''
import os, resource, subprocess, sys, time
started = time.monotonic()
command = subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
seconds = time.monotonic() - started
used = resource.getrusage(resource.RUSAGE_CHILDREN)
errors = command.stderr.decode(errors="replace")
print(errors.strip())
print(f"status {command.returncode}; {seconds:.1f} s; CPU time {used.ru_utime + used.ru_stime:.1f} s; "
      f"most memory {used.ru_maxrss // 1024} MiB")
sys.exit(command.returncode != 0)
'''


def docker(*arguments: str) -> None:
    subprocess.run(['docker', *arguments], check=True, stdout=subprocess.DEVNULL)


def main() -> int:
    spec = importlib.util.spec_from_file_location('bench_rdfs', SHAPES_FILE)
    shapes = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(shapes)

    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('triples', type=int, help='input triples, about')
    parser.add_argument('--memory', default='512m', help='limit of the container, without swap')
    parser.add_argument('--cpus', default='4')
    parser.add_argument('--shape', choices=shapes.SHAPES, default='plain')
    parser.add_argument('--version', help='of the published package; by default the latest')
    parser.add_argument('--command', type=Path, help='a Linux executable to run instead')
    parser.add_argument('--no-scratch', action='store_true', help='give it no writable directory')
    arguments = parser.parse_args()

    volume = f'inference-engine-bench-{uuid.uuid4().hex}'
    docker('volume', 'create', volume)
    try:
        run = ['docker', 'run', '--rm', '-i', '--read-only', '--memory', arguments.memory,
               '--memory-swap', arguments.memory, '--cpus', arguments.cpus]
        if arguments.command:
            run += ['-v', f'{arguments.command.resolve()}:/command:ro']
            command = ['/command']
        else:
            package = 'inference-engine' + (f'=={arguments.version}' if arguments.version else '')
            docker('run', '--rm', '-v', f'{volume}:/data', IMAGE, 'pip', 'install', '--quiet',
                   '--root-user-action', 'ignore', '--target', '/data/package', package)
            run += ['-v', f'{volume}:/data:ro', '-e', 'PYTHONPATH=/data/package',
                    '-e', 'PYTHONDONTWRITEBYTECODE=1']
            command = ['python', '-m', 'inference_engine']
        if not arguments.no_scratch:
            # A volume on the disk of the machine; it is removed with the container.
            run += ['-v', '/tmp']
        run += [IMAGE, 'python', '-c', MEASURE, *command, '--no-metadata', '--input-format', 'nt']
        process = subprocess.Popen(run, stdin=subprocess.PIPE)
        try:
            with io.TextIOWrapper(process.stdin, write_through=False) as graph:
                shapes.SHAPES[arguments.shape](arguments.triples, graph)
        except BrokenPipeError:
            pass  # The command ended early; its status tells why.
        return process.wait()
    finally:
        docker('volume', 'rm', '--force', volume)


if __name__ == '__main__':
    raise SystemExit(main())
