---
title: Sorted column runs
permalink: /architecture/sorted-column-runs/
nav_order: 29
grapharch:
  subject: urn:inference-engine:docs:sorted-column-runs
---
# ADR 0015: Sorted column runs

Status: Accepted. Replaces [ADR 0010](0010-command-line-scratch-storage.md).

## Context

The command kept its terms and triples in an embedded database. Each new triple was
a search and an insertion in every index, and nearly all time went there. The
database could only use one thread, always wrote to disk, and needed a directory
to write in.

Reasoning does not need a database. A round reads whole ranges of rows, derives
many rows, and only then needs to know which of them are new. Nothing is ever
changed or deleted, and nothing outlives the run.

## Decision

### Rows are sorted runs of columns

A triple is a graph and three identifiers of 40 bits. The rows of a graph are a few
*runs*: sorted, distinct, never changed, and packed column by column. The runs come
from `ColumnSession` of `sort-governor`, which sorts in parallel within a fixed
buffer.

A round is a pass over runs:

1. The rows that drive a join are divided over the workers.
2. A worker collects the rows that the first premise binds, sorts them by what the
   next premise looks for, and finds the matches in one forward pass.
3. It sorts what it derives and drops duplicates.
4. One merge combines the rows of all workers and leaves out the known ones. What
   remains is the run of the round.

The result of a round is a set, so it does not depend on the number of workers or
on which of them did what. [ADR 0011](0011-incremental-rounds.md) still determines
which rows a round reads. A run in another order is made the first time that a
rule needs it.

Six runs that follow each other become one. A run that has more than four times the rows of all after it is
written again for them twice, and then stays as it is until they are more. So a graph with few rounds has at most
five runs, and one that grows a little in each of many rounds is not written again every few rounds: with 10,000 equal
rounds, each row is written about 26 times. The number of runs grows with the logarithm of the rows, in whatever
order they come: for a billion rows there are fewer than 50, and usually fewer than ten. No test with a sequence of
rounds came near that limit, only a list that was made for it. Rows that were added since a
round that is still going on are counted apart, since they are not merged with older ones.

A block of 4096 rows can be searched and decoded in groups, so that one probe does
not decode all of it.

### Memory first, then disk

Rows and terms stay in memory while the budget has room, and go to disk only
when it has not. Most graphs never use a scratch file.

- By default the budget is half of the memory of the machine. If a container has a
  limit, it is 75% of that. `--max-memory` overrides both.
- Every part of the store counts what it holds against the budget. Under a limit
  that kills the process, the store also looks at the memory that the process
  really has.
- Each worker needs buffers of its own. A small budget therefore gets fewer
  workers, one for each 32 MiB. `--workers` overrides this.
- Buffers for sorting, merging, reading and formatting are not counted one by one. They
  have fixed parts of the budget instead: what one worker may open or read together
  is its share, not that of all. Only one sort at a time uses every worker.
- Without a usable temporary directory, or when the disk is full, rows stay in
  memory. When that gets short, the run stops with an error that says so, before
  the system ends the process.

Memory and processors are read as follows:

| System | Memory | Processors |
| --- | --- | --- |
| Linux | Control groups of version 1 and 2, with all groups above; else the machine | Affinity and quota |
| macOS | The machine | The machine |
| Windows | The machine; the limit of a job object is not seen | Affinity |

### Scratch files

The files have no name, so nothing is left behind however the command ends. The
exception is Windows, where the system deletes them when they are closed. A few
threads read and write them behind a bounded queue. Files are read at given
positions and are not mapped into memory, because a failed read of mapped memory
ends the process instead of returning an error.

No later run reads these files, so a crash needs no care. Even so, under a limit that
kills the process they are synced whenever a tenth of the budget is not on the disk
yet. The system counts such pages against the limit and cannot free them: with a disk
slower than the workers, a run within its budget was ended for them.

### Terms

Terms are numbered in the order in which they first occur. Their texts are kept
as differences to earlier ones, in groups of 16. A hash table finds a term, and the
stored text decides whether it is the same one.

Once texts are on disk, that check would be a random read for each term. When that
happens, or when the table has outgrown its part of the budget, sorted runs of
hashes take over: many terms are looked up in one pass, and **80 bits of two hashes
decide that two terms are equal**. Both hashes
are SipHash with secret keys that are different in each run, so no input can be made
to collide. For *n* distinct terms the probability that any two are confused is
about *n*² / 2⁸¹: 4 × 10⁻⁹ for a hundred million, 4 × 10⁻⁷ for a billion. Until
then the texts themselves are compared.

A literal is interpreted once, when it is first read. Its value and all datatypes
that contain the value are kept with it. Typing the literals of a graph is a scan.

### Many small graphs

Each graph is closed with the axioms of its datatypes. For a small graph these are
most of the work, and the same for all. The command therefore closes the empty graph
once for each set of datatypes, and starts the graphs from that closure. Rows of
the closure count as known, and rows that a graph asserts itself count as added.

This gives the complete closure. Rules only add rows, so the closure of the empty
graph is contained in that of every graph. A consequence of only known premises is
known. Any other has a premise that is added, and those are what a round reads.

### Memory of freed buffers

The GNU C library keeps freed buffers of the workers, and under a memory limit that
is fatal: 10 million varied triples then do not fit in 512 MiB. One call of `mallopt`
makes blocks of 64 KiB and more go back to the system. It is the only unsafe code,
in a module of its own, and `tests/cli_allocator.rs` fails without it. An environment variable
has the same effect but must be set before the process starts. Another allocator
used more memory.

## What still grows with the input

Rows, terms, literal values and findings all go to disk. In memory remains:

| What | Memory |
| --- | --- |
| Rows | 32 bytes for each 4096 rows of a run |
| Text of terms | 4 bytes for each 16 terms, and about 100 bytes for each 32 KiB of text |
| Hashes of terms | 40 bytes for each 4096 terms |
| Findings | 72 bytes for each 4096 findings |

That is about 0.01 MiB for a million rows in one order, and 0.3 MiB for a million
terms. The inputs, of which there are at most 1024, take one record each.

## Rejected: closing the schema first

A prototype closed the schema of a graph before it read the data, and then derived
each fact about the data in one pass. That took 18% to 25% less processor time. It is
only right if the data cannot change the schema. RDFS allows data that does:
a property can be a subproperty of `rdfs:subClassOf`, and a class of schema terms can
itself be inferred. The condition was found to be incomplete twice, and each time
triples were missing. Without a proof of the condition, the general rounds are the
only evaluation.

## Evidence

- `tests/cli_scratch.rs` compares generated graphs, in which the RDFS vocabulary has
  every position, between one and several workers and between memory and disk. It
  also compares the default output with `--include-axioms`, which does not start
  from a shared closure.
- `src/engine/store/tests.rs` covers a full disk, a failed write, no disk at all and a
  round that is abandoned. No case leaves a file or counted memory behind.
- `tests/cli_memory.rs` measures the memory of a run with more literals than
  the budget has room for.
- Every RDF file of this repository and generated graphs gave the same facts, counts
  and exit status as version 0.1.21, which used the database: 211 graphs with 8 sets
  of options, each with one worker, five, and next to no memory.

## Measurements

`scripts/bench-rdfs.py` on an Apple M3 Max with 16 processors. *Plain* graphs are a
class tree and items with a type, a link and a string each. *Varied* graphs have an
uneven schema, long identifiers and values of several datatypes.

| Graph | Input | Output | Time | CPU time | Memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| Plain | 3,059 | 14,356 | 0.02 s | 0.04 s | 40 MiB |
| Plain | 300,059 | 1,400,356 | 0.32 s | 1.41 s | 155 MiB |
| Plain | 1,000,058 | 4,172,961 | 0.77 s | 3.86 s | 377 MiB |
| Plain, 1 worker | 1,000,058 | 4,172,961 | 3.23 s | 3.32 s | 184 MiB |
| Varied | 1,000,412 | 4,899,019 | 2.00 s | 8.36 s | 661 MiB |
| Varied, 1 worker | 1,000,412 | 4,899,019 | 7.02 s | 7.25 s | 326 MiB |

`scripts/bench-fixed-memory.py` streams a graph into a Linux container on the same
machine. The system ends the command if it takes more than the limit. The time
includes the generation of the graph.

| Graph | Input | Limit | Processors | Time | CPU time | Memory | Scratch |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Plain | 10,000,058 | 512 MiB | 12 | 10.0 s | 46.8 s | 242 MiB | 70 MiB |
| Plain | 10,000,058 | 256 MiB | 12 | 17.5 s | 50.3 s | 160 MiB | 225 MiB |
| Varied | 9,996,485 | 512 MiB | 12 | 31.9 s | 110.5 s | 369 MiB | 710 MiB |
| Varied | 9,996,485 | 256 MiB | 12 | 50.8 s | 164.6 s | 194 MiB | 695 MiB |
| Plain | 1,000,058 | 256 MiB | 0.5 | 6.8 s | 3.4 s | 42 MiB | none |
| Varied | 1,000,033 | 256 MiB | 0.5 | 15.7 s | 7.9 s | 89 MiB | none |

Beyond memory, most of the time goes to the output: its rows need the texts of terms
that lie anywhere in the scratch files, and each is a read of its own.

## Consequences

- The command uses all processors and up to half of the memory of the machine,
  unless `--workers` and `--max-memory` say otherwise.
- `--max-scratch-bytes` limits the files that are used when memory is short. A run
  that fits in memory never reaches it.
- Facts come out in another order, and the order can differ between runs. The set
  of facts is always the same.
- Rules with other join patterns can use the same runs. Their premises are looked up
  by sorted probes, as here.
