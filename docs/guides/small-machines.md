---
title: Run it with little memory
description: Limit the memory and processors of inference-engine, also in a container.
permalink: /guides/small-machines/
parent: Guides
nav_order: 10
grapharch:
  subject: urn:inference-engine:docs:small-machines
---
# Run it with little memory

You can give it any file, as long as the disk has room for the work. When memory is short it
moves facts to the disk. That is slower, but it completes.

By default it uses half of the memory of the machine, and every processor. In a Linux container it
sees the limits and uses 75% of the memory.

## Set a limit

On a machine that others use too:

```bash
inference-engine --max-memory 1024 --workers 4 large.nt -o complete.nq
```

`--max-memory` is in MiB. The command can use somewhat more than that, so stay below a hard
limit. On a Mac, the memory shown can be up to twice as much.

## Run it in a container

```bash
docker run --rm -i --memory 256m python:3.13-slim \
  sh -c 'pip install -q inference-engine && inference-engine' < large.nt > complete.nq
```

No limits have to be passed on; it finds them. For repeated use, make an image with the package
installed.

A million varied triples need no more than 64 MiB in a Linux container.

## Choose where it writes

Temporary files go to the temporary directory of the system. Choose another disk if that one is
small:

```bash
inference-engine --scratch-dir /mnt/large-disk large.nt -o complete.nq
```

They disappear when the command ends, also after a crash. If it cannot write at all, it works
in memory only, and stops with an error when that is full.

## Make the result smaller

Fewer rules give fewer facts, and take less time:

- `--rules owl-relational` leaves out the many small facts of RDFS.
- `--emit inferred` writes only the new facts.
- `--max-inferred 1000000` stops with an error if there would be more than a million.

The [command-line reference](../cli.md#working-storage-and-limits) has all limits.
