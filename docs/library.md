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
- **Many small graphs.** Make one `Engine` and run it for each graph, also at the same time. The first
  run prepares the built-in rules, and later runs and clones use them again.
- **Findings alone.** `Engine::findings_only` does what `inference-engine check` does.
- **Shapes.** The engine checks your data against the [SHACL shapes](cli.md#check-data-against-shapes)
  it finds in the data, or against others that you give with `Engine::shapes`. With
  `Engine::shapes_on` they see inferred facts too.
- **Your own rules.** `Engine::rules` adds rules written in [SPARQL 1.2 RL](sparql-rl.md).
  [Rules in SHACL](cli.md#rules-in-shacl) run from where the shapes are, as with the command. If later
  facts make a `NOT` wrong, the finding `FindingKind::OverturnedRule` says so, and the graph has the
  conclusions of the other rule sets alone.
- **Limits.** You can limit memory, threads, scratch files, facts and work. A run that reaches a
  limit ends with `RunEnd::Limit`, and what it gave until then is true.
- **Cancelling.** Drop the future. The engine has threads of its own and never blocks yours.

This interface is experimental and can change in any release. The
[API documentation](https://docs.rs/inference-engine/latest/inference_engine/engine/) has all of it.

## Use your own storage

Your application supplies a storage adapter. The engine uses it to read the selected graph,
to look up matching facts and to store temporary results. It does not need the whole graph in
memory. [Current capabilities](alpha-scope.md#using-your-own-database) says which parts are
ready, and the [API documentation](https://docs.rs/inference-engine) lists every type.

## Decide whether a graph follows from another

- [Source preparation](rdfs-source.md) adds the facts that the standard always states, and checks literals.
- [Context for a question](rdfs-context.md) adds the standard vocabulary that a question needs.
- [Triple terms in a question](rdfs-targets.md) handles triples that are used as terms.
- [Does one graph follow from another?](rdfs-ground.md) answers with yes or no for simple graphs.
- [Graphs with a schema](rdfs-schema.md) also handles subclasses, subproperties, domains and ranges.
- [Results of the older W3C tests](rdfs-inherited.md) lists each RDF 1.1 test.

## Compare graphs and values

- [Values of datatypes](numeric-datatypes.md) compares numbers, dates and other values.
- [Are two graphs the same?](isomorphism.md) compares graphs, whatever their blank nodes are called.
- [Check graphs before you use them](set-admission.md) finds graphs or names that are there twice.

## Match text

`xpath_pattern::XPathPattern` matches text with the regular expressions of XPath, which SPARQL and SHACL
use, and replaces what matches. A pattern that XPath does not have is an error, unless you accept
what can mean nothing else, such as `\/` or a lone `]`, with `PatternOptions`. The feature
`xpath-back-references` adds back-references such as `\1`, with a limit on the steps of a match.

## Rules of your own

- [SPARQL 1.2 RL rules](sparql-rl.md#use-it-from-rust) reads, checks and runs rules. The complete engine
  runs all of them. Over a store of your own, rules with patterns and `NOT` run; those with `FILTER`,
  `SET`, `GROUP`, `GROUND` or new terms are refused.
- [SHACL 1.2 controller](shacl12.md) runs a schedule of rules that you supply. It is in development.

## Design

[ADR 0001](adr/0001-datalog-kernel-storage-and-graph-scope.md) explains how the engine is built.

## Ask simple questions about a graph

`graph_analysis::GraphInspector` answers questions about a dataset in your own storage: whether it
has a named graph, whether a term is a node of a graph, whether a term occurs anywhere in it, and whether
the graph has blank nodes.

- Named graphs without any triples count too. You select the default graph separately.
- A node of a graph is a subject or an object of one of its triples. A term that is only inside a
  triple term is not a node, but it does occur in the graph.
- You only get an answer when everything was read. A storage error, a limit or a cancelled call is an
  error, also when the answer was already found.
- Your storage must not change the dataset during the call, and must list its graphs correctly. The
  inspector does not check that.

[Inspection](design/graph-analysis.md#inspection) has the details.
