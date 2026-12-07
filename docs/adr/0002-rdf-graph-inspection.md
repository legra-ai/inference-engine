---
title: Snapshot-bound RDF graph inspection
permalink: /graph-inspection-architecture/
nav_order: 16
grapharch:
  subject: urn:inference-engine:docs:graph-inspection-architecture
---
# ADR 0002: Snapshot-bound RDF graph inspection

Status: Accepted

## Decision

`graph_analysis` implements asynchronous inspection over caller-owned immutable
RDF dataset snapshots, following [ADR 0001](0001-datalog-kernel-storage-and-graph-scope.md).
An [RDF dataset](https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset)
has a distinct logical default graph and named graphs whose existence is
independent of their triples. The snapshot exposes a named-graph catalog and
selected graph views through the shared `TripleSource` interface. An empty
named graph has a catalog entry and an empty graph view; an absent named graph
has no view. Checked graph-name keys represent IRIs or scoped blank nodes.

The catalog, graph views, cursors and `EntailmentTerms` access share one immutable
epoch and exact identity domain. Adapters enforce standard RDF term admission,
checked graph-name identity, graph selection and stable reads. Creating a snapshot
or opening a cursor must not copy a graph or dictionary into retained memory.
These provider obligations are not independently established by an inspection
result or a small fixture. Shared structural models own individual RDF values;
this module owns bounded execution over relations, without private backend APIs.

[RDF graph nodes](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-triples)
are asserted subjects and objects. Predicate and nested-component appearances
alone do not make a term a graph node. Graph occurrence and groundness inspection
reuse `Rdf12OccurrenceCursor` and its bounded iterative traversal of
[direct and nested terms](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-terms).
Metadata IRIs do not become occurrences, and nested triples do not become
assertions. Exact term identity is distinct from datatype value equivalence.

Boolean membership and groundness queries consume their entire selected cursor,
including successful EOF and a final cancellation check. A found term or blank
node does not permit an early successful result that hides a later error.
Storage errors, cancellation, missing graphs, exhausted operation work, and
nested traversal limits are typed failures. The caller discards results based on
incomplete traversal. Physical duplicate records and scan order do not change
logical membership; work budgets count physical operations rather than unique
cardinality. Inspection does not establish graph-set uniqueness, dataset-name
uniqueness, graph isomorphism or complete RDF conformance from provider promises.

Every operation bounds opens, cursor reads and term lookups. Recursive occurrence
traversal additionally bounds root reads, decompositions, emitted appearances and
retained depth through `OccurrenceLimits`. Retained state consists of one graph
view, one cursor, bounded term handles, counters and the bounded traversal stack.
Graph-sized indexes, deduplication tables and search state are outside this API.
Caller adapters own transport payload, cache, storage and aggregate I/O budgets.

Verification includes requirement-linked Rust unit tests and an actual persisted
adapter exercising empty graphs, default/named isolation, late failures and
cancellation. Small persisted fixtures demonstrate those behaviors without
certifying scalability beyond their configured bounds.
