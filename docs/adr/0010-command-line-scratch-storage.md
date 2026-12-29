---
title: Command-line scratch storage
permalink: /architecture/scratch-storage/
nav_order: 24
grapharch:
  subject: urn:inference-engine:docs:scratch-storage
---
# ADR 0010: Command-line scratch storage

[ADR 0015](0015-sorted-column-runs.md) decides how the command stores terms and triples. This page has the design with a
database, and why it was too slow.

## Context

The command keeps its dictionary and triples in a private `redb` database, so
that a graph never has to fit in memory. `redb` is a blocking library with one
writer at a time. The first adapter called it like this:

- Each row read, membership check and insertion was a separate blocking task.
- Each insertion waited for the previous one.
- A transaction was committed, with a full disk sync, after every 128 triples.
- A cursor reopened its table and searched for its place again for every row.
- Every record was flushed to the output.

Inferring 14,477 triples from 3,059 took 19 s, of which 4 s was computation.
`redb` never changes a committed page: the first change after a commit copies
it. New triples fall in random places of three indexes, so nearly every one of
them copied several pages. The scratch file grew by about 4 KB per triple, and
an input of 30,059 triples exceeded the default limit of 1 GiB.

## Decision

### One storage thread

One thread owns the database, the dictionary and the output. The reasoner and
the parser are asynchronous and never call `redb`. They send requests through a
bounded queue and are suspended while it is full. Requests take effect in the
order in which they are sent.

- An inferred triple is sent without waiting for its outcome. Storage ignores
  one that it already has, and counts the new ones. `ReasoningStore::stage` and
  `settle` give this to every rule executor. Their default implementations
  insert one triple at a time, so other stores need no change.
- A cursor is a stream of rows. Its reader states how many rows it has room for,
  and storage sends at most that many. The demand grows from 32 to 1,024 while a
  scan continues. A reader that stops leaves nothing behind in storage.
- Independent reads can overlap. Literals are opened up to 64 ahead of the one
  being checked, and are still used in order.
- Parsing has its own thread, because the source of the input can block.

A dedicated thread was chosen over a pool of blocking tasks because a write
transaction and its tables cannot move between tasks, and reopening them was
most of the cost of a request.

### One open transaction

Rows are only added. Each gets the next *position*, and a snapshot is the
position at which it was taken: a cursor skips later rows. This replaces the
read transactions, which kept every older page alive.

All work happens in one write transaction, which changes its own pages in place.
It is committed after every four million rows, only because `redb` keeps a small
record in memory for each page that a transaction allocates.

Nothing is synced to disk. The database is deleted when the command ends and is
never reopened, so there is nothing to recover after a crash.

### Indexes that catch up

New rows go to a log in the order of insertion. A snapshot shows no row that is
newer than itself, so the indexes can fall behind until a scan needs them.

- Each index is extended from the log, 256 Ki rows at a time in key order.
  Neighbouring rows then change the same page once, instead of a random page each.
- An index that no rule reads is never built. The profiles of the command never
  read the one that starts with the object.
- The rows added in one round also get a small index of their own, because each
  rule scans them.
- Whether a row is new is decided first by an 8 MiB bit filter and the set of rows
  that are not indexed yet. The index is read only when these cannot tell.

### Compact keys

Term identifiers are 40 bits. Six of these state the kind of the term and, for a
literal, its datatype, so the most frequent questions about a term need no
storage access. An index key is one graph and three identifiers: 20 bytes.

### Proofs are not stored

The previous adapter stored a proof with every inferred triple. Nothing read
them. The library still passes the proof of each inference to its store.

### Output

The storage thread also writes the output. While input is read, records are
flushed whenever the thread has no more work. During inference they are flushed
at most 50 ms after they were written.

## Measurements

`scripts/bench-rdfs.py` generates a class tree, properties with domains and ranges,
and items with a type, a link and a string each, and runs the command over it with
`--rules rdfs`. These are results on an Apple M3 Max with 16 CPUs that was also
building other software; the last column is its load average. The two smaller
sizes ran five times and the others three times. Memory and scratch are the
highest of the runs.

| Input | Output | Time, median (range) | CPU time | Memory | Scratch | Load |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 3,059 | 14,536 | 0.10 s (0.09–0.27) | 0.12 s | 28 MiB | 2 MiB | 41–41 |
| 30,059 | 140,536 | 0.87 s (0.83–0.88) | 1.25 s | 62 MiB | 34 MiB | 41–41 |
| 300,059 | 1,400,536 | 12.28 s (12.09–12.46) | 16.43 s | 262 MiB | 272 MiB | 41–68 |
| 1,000,058 | 4,173,141 | 51.45 s (48.43–62.46) | 62.73 s | 321 MiB | 1088 MiB | 44–65 |

Version 0.1.16 took 9.08 s for the smallest graph (7.25–10.81, three runs at load
28–46) and one run of 153 s, at load 60, for the second one, with a raised scratch
limit. Of the improvement for the second graph, one storage thread and one open
transaction brought the median to 6.0 s. [Rounds over added
triples](0011-incremental-rounds.md) and indexes that catch up did the rest.

What remains is mostly the cost of `redb` itself: each stored row is one search and
one insertion in each index that is used.

## Consequences

- Memory is bounded by the 64 MiB database cache, the queues, the open cursors
  and the fixed structures above. It does not grow with the graph beyond that.
- The number of new triples can lag behind the sent ones, so a run can notice
  that it exceeded `--max-inferred` slightly later. Storage itself never stores
  more than the limit.
- A storage failure ends the thread. Every later request reports its reason.
