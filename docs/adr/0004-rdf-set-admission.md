---
title: RDF graph-set and dataset-name admission
permalink: /set-admission-architecture/
nav_order: 18
grapharch:
  subject: urn:inference-engine:docs:set-admission-architecture
---
# ADR 0004: RDF graph-set and dataset-name admission

## Context

An [RDF graph](https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-rdf-graph) is an exact set of triples, and a
[graph name](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset) selects one graph value. A dataset can arrive in
declarations that repeat triples or graph names. If two declarations of a name disagree, merging them hides the disagreement.

## Decision

`graph_analysis::admission` builds an isolated candidate for a dataset from one default graph and a stream of independently
declared named graphs.

- **Declarations keep their boundaries.** They are not parts of a flat stream of quads that are combined under a name.
- **Repeated triples** in one declaration count once.
- **Repeated names** are admitted only if their exact sets of triples are equal, also for empty graphs. Otherwise the result is
  a typed error, never a union, an overwrite, a choice of one or a partial candidate.
- **Identity** is exact RDF identity. Equal datatype values are not equal terms. Graphs that are isomorphic but have other
  blank nodes are not equal. Blank nodes get no scope per graph.
- **Empty named graphs** are in the catalog, independently of triples.
- **Memory.** Graph names, triples, counts and marks are in indexed storage of the caller, which can go to disk.
- **Complete reads.** A candidate is sealed only after every declaration was read to its end and a last check for
  cancellation. An error in a source or in storage, cancellation or an exhausted budget suppresses any conclusion.
- **Cleanup.** Sealing and aborting stay possible after normal work is exhausted. A failed seal, or a cancellation during it,
  aborts the candidate. An error in cleanup keeps the original error. A caller that drops the future must abort its
  transaction.

The caller owns the stability of the input: all views share one immutable epoch and one checked identity domain. It also owns
the check that the input is still current, and atomic publication, as in
[ADR 0001](0001-datalog-kernel-storage-and-graph-scope.md). A sealed candidate passes to the caller. It carries no authority to
publish and is no certificate of conformance.

## Alternatives

- **A flat stream of quads as input.** It does not say where a declaration ends, so a disagreement cannot be seen.
- **Merge declarations with the same name, or let the last one win.** Both change what the input says without telling anyone.

## Consequences

- A repeated graph costs a lookup for each of its triples.
- Stores for inference and provenance, and snapshots of admitted datasets, are other capabilities and no targets of admission.

[Design](../design/graph-analysis.md#admission-of-graph-declarations) explains how it works.
