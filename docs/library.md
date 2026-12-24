---
title: Rust library
description: The Rust interfaces of inference-engine for applications that have their own storage.
permalink: /library/
nav_order: 10
grapharch:
  subject: urn:inference-engine:docs:library
---
# Rust library

These pages are for developers who build the engine into their own application. To infer
facts from files, use the [command](cli.md) instead.

Your application supplies a storage adapter. The engine uses it to read the selected graph,
to look up matching facts and to store temporary results. It does not need the whole graph in
memory. [Current capabilities](alpha-scope.md#connecting-a-graph-database) says which parts are
ready, and the [API documentation](https://docs.rs/inference-engine) lists every type.

## Decide whether a graph follows from another

- [Source preparation](rdfs-source.md) adds the standard starting facts and checks literals.
- [Target context](rdfs-context.md) brings in the vocabulary that a question needs.
- [Proposition construction](rdfs-targets.md) handles triples used as terms.
- [Checked entailment decisions](rdfs-ground.md) proves or refutes within a checked fragment.
- [RDFS decisions with schema](rdfs-schema.md) does so for ordinary schemas.
- [Inherited semantic test matrix](rdfs-inherited.md) relates the W3C tests to the engine.

## Compare graphs and values

- [Selected datatype value proofs](numeric-datatypes.md) compares numbers, dates and other values.
- [Graph and dataset isomorphism](isomorphism.md) finds whether two graphs are the same.
- [Graph-set and dataset-name admission](set-admission.md) indexes declared graphs.

## Rules in development

- [SHACL 1.2 controller](shacl12.md) runs a schedule of rules that you supply.
- [SPARQL 1.2 RL rules](sparql-rl.md) reads, checks and runs rules of your own, so far without filters, calculated values and groups.

## Design

[Kernel architecture and graph scope](adr/0001-datalog-kernel-storage-and-graph-scope.md)
describes the foundation.

## Snapshot-bound graph inspection

`graph_analysis::GraphInspector` queries caller-owned immutable dataset snapshots
through `DatasetSnapshot`, reusing `TripleSource` views and the bounded recursive
occurrence cursor. The named catalog retains empty graphs and checked IRI or
scoped blank names; the default graph is selected separately. Node membership
uses only asserted subjects/objects. Occurrence and groundness queries traverse
nested triple terms without asserting their contents.

Boolean results require complete cursor EOF and final cancellation checks, even
after a matching term or blank is found. Storage/cancellation/work/nesting limits
are errors. Duplicate physical records do not change logical membership. Adapter
admission, snapshot stability and catalog correctness are explicit prerequisites;
these operations do not establish graph/name uniqueness or graph isomorphism.
See [ADR 0002](adr/0002-rdf-graph-inspection.md) for the contract.
