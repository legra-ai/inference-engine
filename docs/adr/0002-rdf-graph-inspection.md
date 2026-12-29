---
title: Snapshot-bound RDF graph inspection
permalink: /graph-inspection-architecture/
nav_order: 16
grapharch:
  subject: urn:inference-engine:docs:graph-inspection-architecture
---
# ADR 0002: Snapshot-bound RDF graph inspection

## Context

An application can ask simple questions about an
[RDF dataset](https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset) in its own storage: whether a named graph
exists, whether a term occurs in a graph, and whether a graph has blank nodes. The dataset can be larger than memory, and a
read can fail after the answer was already found.

## Decision

`graph_analysis` inspects immutable dataset snapshots of the caller asynchronously, by the rules of
[ADR 0001](0001-datalog-kernel-storage-and-graph-scope.md).

- **Graphs.** The default graph is distinct from named graphs. A named graph exists independently of its triples: an empty one
  is in the catalog and has an empty view, and an absent one has no view.
- **Nodes.** A [node of a graph](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-triples) is an asserted subject
  or object. A term that is only a predicate or a part of a triple term is not a node. It does occur in the graph.
- **Occurrences.** IRIs in the metadata of a literal are not occurrences, and a nested triple is not an assertion.
- **Identity.** Terms are compared by exact RDF identity, never by datatype value.
- **Complete reads.** An answer needs the whole selected input, read to a successful end, and a last check for cancellation. A
  term or blank node that was found never hides a later error.
- **Failures.** Storage errors, cancellation, a missing graph and exhausted limits are typed errors. The caller discards what
  an incomplete traversal found.
- **Duplicates and order** of physical records do not change an answer. Budgets count physical operations.
- **Memory.** Every operation is bounded. Indexes, deduplication tables and search state of the size of a graph are outside
  this API.

The adapter owns the admission of standard RDF terms, checked graph names, the selection of graphs and stable reads. The catalog,
the graph views and the access to terms share one immutable epoch and one identity domain. Creating a snapshot or opening a
cursor must not copy a graph or dictionary into memory. The adapter also owns its budgets for transport, cache, storage and
I/O. The shared structural models own individual RDF values, and this module owns bounded execution over relations. It uses no
private backend API.

## Consequences

- An answer costs a complete scan, also when a term is found at once.
- An answer does not prove that the adapter keeps its promises. Inspection does not establish that graphs are sets, that graph
  names are unique, that graphs are isomorphic, or conformance with RDF.

[Design](../design/graph-analysis.md#inspection) explains how it works.
