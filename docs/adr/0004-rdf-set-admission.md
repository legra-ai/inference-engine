---
title: RDF graph-set and dataset-name admission
permalink: /set-admission-architecture/
nav_order: 18
grapharch:
  subject: urn:inference-engine:docs:set-admission-architecture
---
# ADR 0004: RDF graph-set and dataset-name admission

Status: Accepted

## Decision

`graph_analysis::admission` constructs isolated RDF dataset candidates from one
default graph and a stream of independently declared named graphs. An
[RDF graph](https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-rdf-graph)
is an exact triple set; [dataset graph names](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset)
uniquely select graph values. Input declarations preserve boundaries: they are
not fragments of a flat quad stream that implicitly union under a name.

First declarations insert triples idempotently into caller-owned indexed storage.
Repeated names are admitted only when their exact triple sets equal the first
value, including empty graphs. Distinct physical handles may describe the same
set. Blank-renamed isomorphic graphs are not equal graph values. Empty named
graphs have catalog entries independently of triples.

Input views share one immutable epoch and exact checked RDF identity domain.
Identity does not substitute datatype value equality or infer a blank scope per
graph. Snapshot stability is a provider premise. Input currentness and atomic
publication are caller responsibilities, as defined by
[ADR 0001](0001-datalog-kernel-storage-and-graph-scope.md).

Graph-sized names, triple keys, counts and membership marks reside in indexed,
spillable caller storage. A fresh declaration ordinal marks distinct canonical
members during repeated-set comparison. Inclusion plus equal distinct counts
establishes exact set equality. The coordinator retains bounded handles,
counters, views and cursors; storage implementations bound caches and I/O.

Admission acquires a fresh exclusive staging lease. Complete graph and declaration
EOF plus final cancellation checks precede candidate sealing. Conflicts are typed
failures, never a union, overwrite, successful inequality or partial candidate.
Storage, source, cancellation and budget failures suppress semantic conclusions.
Reserved terminal calls permit sealing and abort after normal work exhaustion.
A failed seal or cancellation during sealing aborts the candidate. Cleanup failure
retains the original failure. Backend cleanup has its own bounded transaction and
I/O contract; one callback does not imply constant cleanup work.

Only a successful sealed candidate transfers ownership to the caller; it conveys
no publication authority or global conformance certificate. Dropping the operation
future requires caller transaction abort. No asynchronous Drop or background
successful cleanup is assumed. Inference/provenance stores and immutable admitted
dataset snapshots are separate capabilities, not admission sinks.
