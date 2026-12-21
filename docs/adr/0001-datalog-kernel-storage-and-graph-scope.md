---
title: Datalog kernel, storage and graph scope
permalink: /architecture/
nav_order: 15
grapharch:
  subject: urn:inference-engine:docs:architecture
---
# ADR 0001: Datalog kernel, storage and graph scope

Status: Accepted

## Decision

`inference-engine` owns a reusable, storage-independent
[Datalog](https://www.w3.org/TR/rif-core/#Overview) execution kernel.
A Datalog program is a set of declarative rules relating facts, with an explicit
contract for any built-in operations or language extensions. RDF reasoning
profiles compile into this shared representation. The kernel executes their
rules through asynchronous storage adapters, with bounded memory and explicit
input and output graph scope.

This decision specifies architecture requirements. [Current capabilities](../alpha-scope.md)
describes implemented features and [Conformance and testing](../conformance.md)
records their evidence. An architectural requirement is not a capability claim.

## Semantic and execution ownership

[`datalog-structural-model`](https://github.com/legra-ai/datalog-structural-model)
owns the checked program, rule and term representations, built-in contracts and
program analysis. [`rdf-reasoning`](https://github.com/legra-ai/rdf-reasoning)
owns shared RDF/RDFS/OWL rule definitions, semantic helpers and profile
compilation. `inference-engine` owns rule planning, joins, recursion, fixed-point
evaluation and the execution of declared operations against caller-owned storage.

Declarative inference rules use the shared rule representation wherever their
translation preserves the required semantics. A profile does not acquire a
separate hard-coded evaluator. Native services implement operations such as
streaming datatype validation and exact value comparison through explicit
contracts. Auxiliary relations express reusable intermediate facts, including
list membership. Equality, negation, aggregation, witnesses and term construction
have explicit semantics, admission requirements and termination conditions;
their availability is not inferred from the ability to serialize a program.

RDFS reasoning must conform to
[RDF 1.2 Semantics](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/),
including its RDFS entailment requirements. OWL-RL reasoning must implement its
declared [OWL 2 RL/RDF rule contract](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules). Versioned reference
compatibility profiles keep deliberate reference behavior distinct from standard
semantics. RDF term identity is distinct from datatype value equality and
`owl:sameAs`; an equality optimization must preserve the selected semantics.

The kernel reports completed execution only after the selected procedure reaches
its required completion condition. Consistency and non-entailment controllers
require a justified model or complete decision procedure. A failed positive
match, a work limit, or an empty diagnostic stream supplies no such proof.
SHACL ordering and SPARQL evaluation use explicit orchestration and backend
capabilities; calling them Datalog does not supply missing semantics.

## Bounded memory and on-demand reads

A storage adapter exposes authoritative indexed scans and probes through
asynchronous, fallible cursors. It loads term structure and literal metadata or
payload only when required. Exact database identifiers or bounded shared handles
are valid term representations; execution does not hydrate a dictionary or graph.

A **snapshot** is a stable logical read view for an execution epoch. A database
read transaction, versioned view, or immutable base with an isolated inference
overlay can provide it. Snapshot creation must not require an in-memory copy of
the selected graph. Reads retain their meaning while consequences are staged.

The kernel's retained memory is bounded by configured budgets independently of
graph and closure cardinality. Join intermediates, recursive frontiers, inferred
facts, deduplication, equality indexes and provenance use indexed external
storage when they can grow with the data. Caches, buffers, active cursors, term
payloads, compiled programs and queues have explicit bounds. A backend must not
hide whole-relation materialization behind a cursor or snapshot method.

Streaming permits repeated indexed reads and disk-backed intermediate relations.
It does not require a single pass or immediate final conclusions before input
EOF. Backpressure bounds pending reads and writes. Storage exhaustion,
cancellation and exhausted execution budgets are errors, never successful
truncation or negative semantic verdicts.

## Input and output graphs

An attempt declares its immutable source selection, reasoning scope and output
destination. The default graph is distinct from named graphs. Graph names retain
their exact RDF identity, including scoped blank-node names. Selecting graphs
does not rename RDF terms or merge blank-node identities across documents.

**Graph-local reasoning** uses premises from one selected graph for each local
closure. **Selected-union reasoning** deliberately exposes the set union of a
specified source selection to one rule program. Cross-graph joins require an
explicit selection or graph-aware program; unrelated graphs cannot supply
premises implicitly. A quad contains graph, subject, predicate and object
components. Graph-aware relations preserve those components through planning and
indexed execution. Triple-based profiles operate within a declared graph context;
removing graph columns from an index does not remove that isolation requirement.

Output routing is explicit. A selected union can derive into a designated named
graph; graph-local execution can route results to their corresponding logical
graphs. Assertions and inferred contributions retain separate ownership even
when exposed in the same logical graph. Output routing does not authorize
changing assertions. Reading a previously published closure as fresh assertions
must not create self-supporting inference attempts.

Provenance identifies the rule, selected source epoch and premise references,
including their source graph identities when premises span graphs. Physical
storage partitions are distinct from logical RDF graph names. Provenance is
stored or streamed with bounded memory; the kernel does not accumulate all
alternative proofs. Dataset output preserves graph names. Triple-only output
requires an explicitly selected graph projection or fails when graph names would
be lost.

## Completion and integration

Callers own transactions, assertion storage and publication. A completed run may
promote its isolated inference contribution after checking input currentness.
Failure aborts that contribution. A streaming CLI can expose partial output with
an explicit failure contract; partial output is not a completed closure or a
publishable inference contribution.

The public kernel has no dependency on private Legra storage, identifiers,
protocols or evaluator implementations. Legra can consume the public crate
through its own adapter when correctness, memory use and workload measurements
justify adoption. That integration does not publish private implementation or
require replacing its separate forward- and backward-chaining strategies.
owlrl-turbo integration uses the shared rdflib-turbo runtime and preserves its
declared graph, transaction and public API contracts.

Verification must exercise persisted adapters with selected graph isolation,
stable snapshots, indexed reads after cache eviction, late failures and
cancellation. Scalability evidence measures peak memory and execution behavior
on data exceeding the configured cache; small in-memory fixtures alone cannot
qualify an adapter's bounded-memory contract. Replacement benchmarks compare
semantic results as well as time and memory on the actual integration route.

## References

- [RIF-Core overview](https://www.w3.org/TR/rif-core/#Overview): Datalog foundations,
  declared built-ins and safeness conditions.
- [OWL 2 RL/RDF rules](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules).
- [Database adapter contract](../rdfs-subclass.md#database-adapter).
- [Checked source/scratch identity](../rdfs-schema.md#storage-and-input-identity).
- [CLI graph boundaries and streaming](../cli.md).
