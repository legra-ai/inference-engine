---
title: Datalog kernel
description: What the kernel keeps in memory, what it leaves to storage, and how graphs and provenance pass through it.
permalink: /design/kernel/
parent: Design
nav_order: 1
grapharch:
  subject: urn:inference-engine:docs:kernel-design
---
# Datalog kernel

This page explains how the kernel meets the rules of
[ADR 0001](../adr/0001-datalog-kernel-storage-and-graph-scope.md). The interface that a storage adapter implements is in
[Database adapter](../rdfs-subclass.md#database-adapter).

## From a profile to a run

A profile is compiled into the program of
[`datalog-structural-model`](https://github.com/legra-ai/datalog-structural-model). The kernel plans the joins of its rules,
evaluates them until nothing new follows, and reads and writes through the adapter of the caller.

Some operations are not rules. Native services implement them through explicit contracts: streaming datatype validation and
exact value comparison are examples. Auxiliary relations hold intermediate facts that several rules use, such as list
membership. Rules about lists are in [ADR 0017](../adr/0017-owl2-rl-beyond-the-relational-core.md), and the form of a rule
program is in [ADR 0016](../adr/0016-one-rule-program-form.md).

## Reading

The adapter offers indexed scans and probes as asynchronous cursors that can fail. It loads the structure of a term, and the
metadata or text of a literal, only when they are needed. A term can be an exact database identifier or a shared handle of
bounded size. The dictionary and the graph are never loaded as a whole.

A snapshot is a stable logical view for one execution epoch. An adapter can make one from:

- a read transaction of its database,
- a versioned view,
- an immutable base with a separate overlay for inferred facts.

Reads keep their meaning while consequences are staged. A snapshot method or a cursor must not hide that it loads a whole
relation.

## Memory and storage

| Kept in memory, each with a bound | Kept in indexed external storage when it can grow with the data |
| --- | --- |
| Caches and buffers | Intermediate results of joins |
| Open cursors | Recursive frontiers |
| Term payloads | Inferred facts and deduplication |
| Compiled programs | Equality indexes |
| Queues | Provenance |

Streaming allows repeated indexed reads and intermediate relations on disk. It does not mean a single pass, or final
conclusions before the end of the input. Backpressure bounds the reads and writes that wait.
[ADR 0011](../adr/0011-incremental-rounds.md) has the rules for rounds that read only new facts, and
[ADR 0015](../adr/0015-sorted-column-runs.md) those for the storage of the command.

## Graphs

A quad has a graph, a subject, a predicate and an object. Graph-aware relations keep all four through planning and indexed
execution. A triple-based profile works in one declared graph context. An index without graph columns does not remove the
need to keep graphs apart.

The two scopes for input are:

- **Graph-local reasoning**: the premises of one closure come from one selected graph. Results can go to the logical graph
  that they came from.
- **Selected-union reasoning**: one rule program sees the set union of a specified selection. It can derive into one
  designated named graph.

The names of physical storage partitions are not the names of RDF graphs.

[The command](../cli.md#named-graphs) reasons over each graph by itself.

## Provenance

`Evidence` names the rule and its premises, or the standard that states a fact. It is one reason and not all of them. The
caller knows the source epoch and the graph. Provenance is stored or streamed with bounded memory, and the kernel does not
collect all alternative proofs.

## Verification

Tests use adapters over a persisted database. They exercise:

- isolation of the selected graphs and stable snapshots,
- indexed reads after cache eviction,
- failures late in a run, and cancellation.

Evidence for scalability measures peak memory and execution behavior on data that is larger than the configured cache.
Small fixtures in memory cannot show that an adapter keeps its memory bounded. A benchmark that compares the engine with
something it could replace compares the results as well as time and memory, on the route that the integration really uses.
[Conformance and testing](../conformance.md) has the evidence.
