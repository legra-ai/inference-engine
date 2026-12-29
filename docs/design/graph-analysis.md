---
title: Graph analysis
description: How graph inspection, the isomorphism search and the admission of graph declarations work, and why their answers are complete.
permalink: /design/graph-analysis/
parent: Design
nav_order: 2
grapharch:
  subject: urn:inference-engine:docs:graph-analysis-design
---
# Graph analysis

`graph_analysis` has three operations over datasets in the storage of the caller:

- [inspection](#inspection), by the rules of [ADR 0002](../adr/0002-rdf-graph-inspection.md)
- [the isomorphism search](#isomorphism-search), by the rules of [ADR 0003](../adr/0003-rdf-isomorphism-search.md)
- [admission of graph declarations](#admission-of-graph-declarations), by the rules of
  [ADR 0004](../adr/0004-rdf-set-admission.md)

How to use them is in [Ask simple questions about a graph](../library.md#ask-simple-questions-about-a-graph),
[Are two graphs the same?](../isomorphism.md) and [Check graphs before you use them](../set-admission.md).

## Inspection

### The snapshot

A `DatasetSnapshot` has a catalog of its named graphs, and gives a view of a selected graph through the shared
`TripleSource` interface. An empty named graph has an entry in the catalog and an empty view. An absent named graph has no
view. Checked graph-name keys stand for IRIs or scoped blank nodes. The catalog, the views, the cursors and the access to
terms through `EntailmentTerms` share one immutable epoch and one exact identity domain.

### Traversal

A query about nodes compares the subject and the object of every asserted triple. Queries about occurrences and groundness
use `Rdf12OccurrenceCursor`, which goes through
[direct and nested terms](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-terms) iteratively and with a
bounded stack. IRIs in the metadata of a literal are not occurrences, and nested triples are not assertions.

A query reads its whole cursor, also when it already found the term or a blank node. A last check for cancellation follows.
Duplicate records and the order of a scan do not change the answer.

### Bounds

Each query has a budget of operation steps. It counts opened catalogs, views and scans, cursor reads with the last empty
one, and term lookups. These are physical operations and not distinct terms, so duplicates cost work. Traversal also has
`OccurrenceLimits` for root reads, decompositions, emitted appearances and depth.

Memory holds one graph view, one cursor, term handles of bounded size, counters and the traversal stack. There is no index,
deduplication table or search state of the size of a graph. The adapter has its own budgets for transport, cache, storage
and I/O.

### Verification

Unit tests are linked to the requirements. An adapter over a persisted database is tested with empty graphs, isolation of
default and named graphs, late failures and cancellation. These small fixtures show the behavior. They do not show
scalability beyond their configured bounds.

## Isomorphism search

### The bridge between two sides

The two sides have independent native identities. `IdentityBridge` has three operations. Two project the checked graph
names of each side to the term domain of that side, and the third compares two fixed atomic RDF terms. A comparison streams
the identity through its end within the remaining byte budget, and reports the exact number of bytes. A comparison that is
unsupported or incomplete is an error, never a partial equality.

### Scratch

`IsomorphismScratch` is indexed storage of the caller. It has:

- the blank nodes of each side, without duplicates and with contiguous ordinals,
- the bindings in both directions, which `bind` and `unbind` change atomically,
- the next candidate for each search depth.

An error poisons the attempt, which is exclusive. After it only `finalize` can run.

### The search

1. **Preflight** reads both selected inputs completely, with nested terms and declarations of empty graphs, and indexes the
   blank nodes. One mapping covers the blank nodes in graph names, the default graph, named graphs and nested terms. A
   triple term under the RDF 1.1 identity model is an error.
2. If the numbers of blank nodes differ, the answer is no.
3. The search binds one source blank node per depth to an unused target blank node. It is iterative: the frames are in
   scratch, not in memory, and the number of target blank nodes has no cap.
4. For each complete assignment, `verify` checks the catalog and the triples in both directions. Fixed terms stay fixed,
   and triple terms are compared by component. Every scan is read to its end, also after a mismatch. A check compares each
   triple with all triples of the other side, so its cost grows with the product of the two sizes.

The number of assignments is factorial in the number of blank nodes.

### Bounds and failures

One budget of work covers the whole attempt. The step for `finalize` is reserved before `begin`, so an exhausted budget or
a cancellation does not prevent cleanup. If `finalize` fails, the error keeps an earlier error and there is no answer. The
stack for one term is bounded by the configured term depth. Exhausted work, bytes, depth or counters, a storage failure and
cancellation are typed errors.

### Completeness

Preflight indexes precisely the finite appearing blank sets, including dataset
graph-name blanks and nested components, with exact-key deduplication. Different
cardinalities preclude a bijection. Indexed depth frames enumerate each injective
assignment of n source blanks to n target blanks exactly once, hence every n!
bijection. Fixed atomic identity and componentwise nested identity uniquely extend
that assignment. Two-direction catalog and triple membership are the defining
isomorphism conditions: a successful candidate proves isomorphism; exhaustive
rejection proves non-isomorphism. Incomplete execution supplies neither verdict.
This argument relies on admitted immutable snapshot and scratch/bridge contracts;
finite fixtures are evidence for the controller, not a proof of arbitrary adapters.

## Admission of graph declarations

### Procedure

1. `begin` acquires a fresh and exclusive staging lease.
2. The default graph and then each named declaration is read to its end.
3. The first declaration of a name inserts its triples. An insertion that is already there changes nothing. At the end the
   store seals the graph with its number of distinct triples.
4. A repeated name gets a fresh ordinal. Each of its triples is looked up in the first declaration, and marked with that
   ordinal. The mark tells the first appearance of a triple in this declaration from a repeated one.
5. The two sets are equal if every triple is in the first declaration and the numbers of distinct triples are the same:
   inclusion and equal finite size give equality.
6. After the end of all declarations and a last check for cancellation, `seal` gives the candidate. A conflict that was
   found is reported only then, so that a later read error is not hidden.

Different physical handles can describe the same set.

### Memory, bounds and cleanup

Graph names, triple keys, counts and marks are in indexed storage of the caller, which can go to disk. The coordinator keeps
handles, counters, views and cursors of bounded size. The storage bounds its own caches and I/O.

The work budget reserves three terminal calls: `begin`, `seal` and `abort`. Sealing and aborting are therefore possible after
normal work is exhausted. A failed `seal`, or a cancellation while sealing, aborts the candidate. If `abort` fails too, the
error has both failures. The cleanup of a store has its own bounded contract for transactions and I/O: that it is one call
does not mean that it is a constant amount of work.

Stores for inference and provenance, and immutable snapshots of admitted datasets, are other capabilities. They are not
targets of admission.
