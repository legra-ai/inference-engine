---
title: Complete RDF isomorphism search
permalink: /isomorphism-architecture/
nav_order: 17
grapharch:
  subject: urn:inference-engine:docs:isomorphism-architecture
---
# ADR 0003: Complete RDF isomorphism search

## Context

Two graphs, or two datasets, can differ only in their blank nodes.
[Isomorphism](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism) says that a one-to-one mapping of blank nodes
makes them equal. The two sides can come from different storage, with different identifiers for the same term. In the worst
case the number of mappings is factorial in the number of blank nodes.

## Decision

The engine decides isomorphism by a complete search for a bijection between the blank nodes of two immutable snapshots of the
caller. It follows [ADR 0001](0001-datalog-kernel-storage-and-graph-scope.md) and reads through the snapshots of
[ADR 0002](0002-rdf-graph-inspection.md).

- **The claim.** A successful mapping proves isomorphism. "Not isomorphic" is returned only when all finite bijections are
  exhausted or the numbers of blank nodes differ. The claim relies on the contracts of the snapshots, the bridge and the
  scratch storage.
- **One mapping** covers the whole dataset: blank nodes in graph names, the default graph, named graphs and nested terms.
  The existence of graphs, also of empty ones, and the membership of triples are checked in both directions.
- **Identity.** The caller selects the RDF 1.1 or RDF 1.2 identity contract, and nothing is converted between them. A literal
  is its lexical spelling, datatype, language tag and direction, never its value. Fixed terms stay fixed. Triple terms map by
  component and do not become assertions.
- **The bridge** of the caller compares terms of the two sides exactly and completely, within the byte budget that is left. A
  comparison that is unsupported or incomplete is an error, never partial equality.
- **Scratch.** All state of the size of a graph is in indexed storage of the caller. The search is iterative, and has no cap on
  the number of blank nodes. An error makes the attempt unusable.
- **Limits.** Explicit budgets bound the work. Exhausted work, bytes, depth or counters, a storage failure and cancellation
  are typed errors, never "not isomorphic".
- **Cleanup.** Finalization has its work reserved before the start. If it fails there is no answer, and the error keeps the
  earlier one. A caller that drops the future must abort its transaction. The engine does not assume an asynchronous drop.

## Alternatives

- **Accept a supplied certificate, or a match as for entailment.** Neither finds an isomorphism: a certificate has to be found
  first, and a match for entailment can map two blank nodes to one term.

## Consequences

- The answer is always right, but a search can take factorial time. The engine makes no claim of polynomial time or of
  throughput.
- Tests with finite fixtures are evidence for the search, not a proof about every adapter.

[Design](../design/graph-analysis.md#isomorphism-search) explains how it works, with the
[completeness argument](../design/graph-analysis.md#completeness).
