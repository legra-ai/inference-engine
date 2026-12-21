---
title: Command-line scratch storage
permalink: /architecture/scratch-storage/
nav_order: 24
grapharch:
  subject: urn:inference-engine:docs:scratch-storage
---
# ADR 0010: Command-line scratch storage

Status: Accepted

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

## Consequences

- Memory is bounded by the 64 MiB database cache, the queues and the open
  cursors.
- The number of new triples can lag behind the sent ones, so a run can notice
  that it exceeded `--max-inferred` slightly later. Storage itself never stores
  more than the limit.
- A storage failure ends the thread. Every later request reports its reason.
