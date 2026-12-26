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

There are two ways to use it. The complete engine keeps the graph in its own storage and does what
the command does. The parts below it work on the storage that your application has.

## Run the complete engine

`engine::Engine` reads statements from your application, and gives back the facts that follow and
the problems it found. It has the same rules as the command, finds the same, and writes to disk
what does not fit in memory. It takes no file format: statements come and go as the types of
[`rdf-structural-model`](https://docs.rs/rdf-structural-model).

```toml
[dependencies]
inference-engine = { version = "0.1", default-features = false, features = ["engine"] }
```

```rust
use inference_engine::engine::{Collected, Engine, Statements};

let mut results = Collected::default();
let end = Engine::new().run(Statements::new(statements), &mut results).await?;
if !end.is_clean() {
    for finding in &results.findings {
        println!("{}: {}", finding.kind.title(), finding.message);
    }
}
```

- **Large graphs.** Implement `StatementSource` and `ResultSink` to give statements and take results
  in parts. The engine waits for both, so neither side has to keep everything in memory.
- **Findings alone.** `Engine::findings_only` does what `inference-engine check` does.
- **Shapes.** The engine checks your data against the [SHACL shapes](cli.md#check-data-against-shapes)
  it finds in the data, or against others that you give with `Engine::shapes`.
- **Your own rules.** `Engine::rules` adds rules written in [SPARQL 1.2 RL](sparql-rl.md).
  [Rules in SHACL](cli.md#rules-in-shacl) run from where the shapes are, as with the command.
- **Limits.** You can limit memory, threads, scratch files, facts and work. A run that reaches a
  limit ends with `RunEnd::Limit`, and what it gave until then is true.
- **Cancelling.** Drop the future. The engine has threads of its own and never blocks yours.

This interface is experimental and can change in any release. The
[API documentation](https://docs.rs/inference-engine/latest/inference_engine/engine/) has all of it.

## Use your own storage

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

## Rules of your own

- [SPARQL 1.2 RL rules](sparql-rl.md#use-it-from-rust) reads, checks and runs rules. The complete engine
  runs all of them. Over a store of your own, rules with patterns and `NOT` run; those with `FILTER`,
  `SET`, `GROUP`, `GROUND` or new terms are refused.
- [SHACL 1.2 controller](shacl12.md) runs a schedule of rules that you supply. It is in development.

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
