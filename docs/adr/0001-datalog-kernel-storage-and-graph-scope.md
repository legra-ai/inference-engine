---
title: Datalog kernel, storage and graph scope
permalink: /architecture/
nav_order: 15
grapharch:
  subject: urn:inference-engine:docs:architecture
---
# ADR 0001: Datalog kernel, storage and graph scope

## Context

RDFS, OWL 2 RL and rules of a user need the same work: join facts, apply rules and repeat until nothing new follows. A
[Datalog](https://www.w3.org/TR/rif-core/#Overview) program expresses this as a set of declarative rules relating facts, with
an explicit contract for built-in operations and extensions. Graphs and their consequences can be larger than memory, and
applications already have their own storage.

This decision states requirements. [Current capabilities](../alpha-scope.md) says what the engine can do, and
[Conformance and testing](../conformance.md) has the evidence.

## Decision

### Ownership

- [`datalog-structural-model`](https://github.com/legra-ai/datalog-structural-model) owns the checked representation of
  programs, rules and terms, the contracts of built-ins, and program analysis.
- [`rdf-reasoning`](https://github.com/legra-ai/rdf-reasoning) owns the shared RDF, RDFS and OWL rules, semantic helpers and
  the compilation of profiles.
- `inference-engine` owns one reusable kernel, independent of storage: planning, joins, recursion, evaluation to a fixed
  point, and the execution of declared operations.
- The caller owns storage, transactions and publication.

### Semantics

- A profile compiles into the shared rule form wherever that keeps its semantics. It has no hard-coded evaluator of its own.
  Native services implement other operations through explicit contracts.
- Equality, negation, aggregation, witnesses and the construction of terms have explicit semantics, admission requirements
  and conditions for termination. That a program can be serialized does not mean that they are available.
- RDFS reasoning must conform to [RDF 1.2 Semantics](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/). OWL-RL
  reasoning must implement its declared
  [OWL 2 RL/RDF rules](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules). A profile that
  reproduces the behavior of a reference is versioned and separate from the standard semantics.
- The identity of RDF terms, the equality of datatype values and `owl:sameAs` are three different things. An optimization of
  equality must preserve the selected semantics.
- Execution is complete only when the selected procedure reaches its completion condition. Consistency and non-entailment
  need a justified model or a complete decision procedure. A failed match, a work limit or an empty list of diagnostics proves
  neither.
- SHACL ordering and SPARQL evaluation use explicit orchestration and backend capabilities.

### Memory and reads

- Adapters are asynchronous, with indexed scans and probes that can fail. Terms and literals are loaded only when needed. No
  graph or dictionary is loaded as a whole, and an adapter must not hide such a load behind a cursor or snapshot.
- Execution reads from snapshots: stable views that need no copy of the graph in memory.
- Configured budgets bound memory, independently of the size of the graph and its closure. Everything that grows with the
  data goes to indexed external storage. Backpressure bounds waiting reads and writes.
- Exhausted storage, exhausted budgets and cancellation are errors, never a shortened success or a negative answer.

### Graphs

- A run declares its source graphs, its reasoning scope and its output destination. The default graph is distinct from named
  graphs, and graph names keep their exact identity. Selecting graphs neither renames terms nor merges blank nodes of
  different documents.
- Graph-local reasoning takes premises from one graph. A join across graphs needs an explicit selected union or a graph-aware
  program. Another graph never supplies premises implicitly.
- Asserted and inferred facts have separate owners, also within one logical graph, and output never changes assertions. A
  published closure must not be read back as assertions that support themselves.
- Provenance names the rule, the source epoch and the premises, with their graphs if they span several. The kernel does not
  collect all alternative proofs.
- Dataset output keeps graph names. Output of triples alone needs an explicit choice of a graph, or fails if names would be
  lost.

### Completion and integration

- A completed run can promote its inferred facts after a check that the input is still current. A failed run discards them.
  Partial output of a streaming command is not a closure.
- The public kernel has no dependency on private storage, identifiers, protocols or evaluators of Legra. Legra can use the
  public crate through its own adapter when correctness, memory use and measurements justify it. That does not publish private
  code or replace its own forward- and backward-chaining strategies.
- The integration with owlrl-turbo uses the shared rdflib-turbo runtime and keeps its contracts for graphs, transactions and
  the public API.
- Tests of adapters must use persisted storage. Small fixtures in memory do not prove bounded memory.

## Consequences

- One engine serves all rule languages, and a new profile is mostly a set of rules.
- An adapter has demanding obligations: snapshots, indexes and storage for intermediate results.
- Procedures that prove a "no" need more than rules, and are separate from materialization.

[Design](../design/kernel.md) explains how it works.
