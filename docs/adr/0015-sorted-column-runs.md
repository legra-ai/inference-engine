---
title: Sorted column runs
permalink: /architecture/sorted-column-runs/
nav_order: 29
grapharch:
  subject: urn:inference-engine:docs:sorted-column-runs
---
# ADR 0015: Sorted column runs

## Context

A graph does not have to fit in memory. Reasoning reads whole ranges of rows, derives many rows, and only then needs to
know which of them are new. Nothing is ever changed or deleted, and nothing outlives the run. Most graphs are small enough
for memory, and some machines have little of it, no disk to write to, or a limit that ends the process.

## Decision

- **The command keeps terms and triples in a store of its own**, as sorted, packed runs of rows that never change. It has
  no database.
- **A round is a pass over sorted runs**, on all workers. Its result is a set. Neither the number of workers nor the
  amount of memory changes which facts come out, only their order.
- **Memory first, then disk.** Rows and terms stay in memory while the budget has room, and go to scratch files when it has
  not. Whatever grows with the input can go to disk; what remains in memory for it is a small, known index.
- **The whole process has one budget**: a part of the memory of the machine or of the limit of its container, unless
  `--max-memory` says otherwise. Each part of the store counts what it holds against the budget, or has a fixed share of it.
  Workers follow from the processors and from the budget, unless `--workers` says otherwise.
- **A run stops with an error before the system ends it.** Without a usable default scratch directory, or when the disk
  is full, rows stay in memory until that gets short. A directory that the user names has to be usable.
- **Scratch files disappear however the command ends**, and no later run reads them. They need no recovery, so nothing is
  synced to keep it.
- **Blocking calls never run on a worker.** Files, input and output have threads of their own behind bounded queues, and
  a full queue suspends whoever sends to it.
- **Two terms are the same if their texts are.** Once texts are on disk or the index of terms has outgrown its share, keyed
  hashes of at least 80 bits decide instead. Their keys are secret and new in each run, so no input can be made to
  collide.
- **There is one way of evaluation**, the general rounds of [ADR 0011](0011-incremental-rounds.md), for every graph.

## Alternatives

- **An embedded database for terms and triples.** Each new triple is a search and an insertion in every index, and nearly
  all time goes there. New triples fall in random places, so nearly every one rewrites pages. The database has one writer
  and thus uses one thread, always writes to disk, needs a directory to write in, and blocks its caller. One thread that
  owns it, one transaction for the whole run, no syncs, and indexes that are built in bulk only when something reads them
  make it several times faster. What then remains is mostly the cost of the database itself. It offers changes, deletions
  and recovery, and a run needs none of these.
- **To close the schema of a graph first, and then derive each fact about the data in one pass.** That takes about a fifth
  less processor time. It is only right if the data cannot change the schema, and RDFS allows data that does: a property
  can be a subproperty of `rdfs:subClassOf`, and a class of schema terms can itself be inferred. No condition for it is
  proven to be complete, and an incomplete one loses triples.
- **Scratch files that are mapped into memory.** A failed read then ends the process instead of returning an error.
- **To compare the texts of terms that are on disk.** That is a random read for each term.
- **Another memory allocator, or an environment variable, to return freed memory.** Other allocators use more memory. The
  variable has to be set before the process starts.

## Consequences

- The command uses all processors and up to half of the memory of a machine. Those who share it set `--max-memory` and
  `--workers`.
- Facts come out in another order, and the order can differ between runs.
- Two different terms can be taken for one, with a probability of about 4 × 10⁻⁷ for a billion terms whose texts are on
  disk.
- `--max-scratch-bytes` never stops a run that fits in memory.
- One call into the C library, to return freed memory to the system, is the only unsafe code. It has a module of its own.
- Rules with other forms of joins use the same runs.

[Design](../design/storage.md) explains how it works, with its limits and measurements.
