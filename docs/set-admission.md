---
title: Graph-set and dataset-name admission
permalink: /set-admission/
parent: Rust library
nav_order: 9
grapharch:
  subject: urn:inference-engine:docs:set-admission
---
# Graph-set and dataset-name admission

`graph_analysis::admission::DatasetAdmission` constructs an isolated dataset
candidate through caller-owned indexed storage. It deduplicates exact triples
and admits repeated named-graph declarations only when their complete triple
sets equal the first declaration. A name paired with different graph content
produces a typed conflict and aborts the candidate. It never merges, overwrites,
or selects one conflicting declaration.

An empty named graph is a real catalog entry. Repeating that empty declaration
is harmless; pairing the same name with a nonempty graph conflicts. Different
physical graph handles can describe the same exact set. Merely isomorphic graphs
with different scoped blank terms are different values for this operation.

## Input and output contracts

`DatasetDeclarations` opens one default graph and a complete
`GraphDeclarationCursor` of independent `(name, graph)` declarations.
`TripleSource` supplies each immutable graph's rows. The input shares one checked
RDF identity domain and stable epoch, with bounded handle clones. Exact RDF
identity differs from datatype value equality. Default and named graphs are
separate; blank scope is not reset per graph. This operation does not establish
term admission or prove an adapter's snapshot stability.

`DatasetSetStore` owns a fresh exclusive candidate, indexed graph-name slots,
triple membership and per-declaration membership marks. Those relations spill
when they grow with the dataset. First graphs insert triples idempotently;
repeated declarations probe membership and mark distinct canonical members.
Membership inclusion and equal distinct counts prove exact set equality.
No graph-sized collection is retained by the coordinator.

The returned candidate handle grants no publication authority. The caller checks
input currentness and atomically publishes its owned candidate. A raw flat quad
stream usually means union by graph name; it is not an interchangeable encoding
of the explicit declaration boundaries required here.

## Completion and refusal

`AdmissionLimits` caps physical operation calls, including reads, opens and indexed
writes. Three calls are reserved before acquiring state for begin, candidate
sealing and possible abort. Backend cache, payload, transaction, I/O and cleanup
bounds are separate adapter requirements; one cleanup callback does not imply
constant physical cleanup work.

Complete graph and declaration EOF and final cancellation checks precede success.
A detected content conflict does not hide a later source failure. Storage errors,
cancellation, work exhaustion and counter overflow are typed failures. Failed
sealing or cancellation during sealing triggers abort; a cleanup failure retains
its original cause and suppresses a publishable candidate. Dropping the operation
future requires caller transaction abort, not asynchronous Drop.

See [ADR 0004](adr/0004-rdf-set-admission.md) for ownership and invariants. Unit
fixtures establish finite semantic and failure cases; they do not certify an
arbitrary native adapter's scalability or all RDF conformance.
