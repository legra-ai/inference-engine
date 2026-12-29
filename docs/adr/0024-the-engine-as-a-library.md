---
title: The engine as a library
permalink: /architecture/engine-library/
nav_order: 38
grapharch:
  subject: urn:inference-engine:docs:engine-library
---
# ADR 0024: The engine as a library

## Context

The complete engine is a store that spills to disk, bulk joins, equality with representatives, and findings
with names and messages. Programs need it inside their own process: GraphArch checks the RDF that it documents
during a build, a [Python API](0030-python-api.md) gives facts and findings for a graph, and rdflib-turbo adds facts to its store.

A program that has only the rules and brings a store of its own would have a second evaluation, slower than that of
the command and with findings that can differ.

## Decision

**There is one evaluation.** The public module `engine`, behind a feature of the same name, owns the store, the
evaluation and the findings. The command uses the same ones. The same input, rules and limits have the same findings
for everyone, as [ADR 0019](0019-check-command.md) requires of `check`. The command keeps the parsers, the
serializers, its options, Git and the metadata of a run.

**The interface is experimental.** It can change in any release, and the documentation of the module says so.

### Input and output

- **Statements come from a source, and facts and findings go to a sink.** Both have the types of `rdf-structural-model`.
  The API has no type of a parser and no text form of a statement.
- **Blank nodes are the same if they have the same scope and label.** The nodes that the engine makes have a scope of
  their own, and a run refuses input with that scope. A caller that chains runs gives each another one.
- **Each graph is reasoned over by itself.** Only a caller that gives two graphs as one finds a contradiction between them.
- **The choices of a run and their defaults are those of the command**: rules, equal numbers, ignored datatypes, equal
  terms in the output, and facts or findings alone.
- **[Shapes](0025-shacl-validation.md) among the statements are used**, unless the caller gives them apart from the data.

### Findings

- **A finding has a kind from a closed list, or the constraint component of a shape**, with an IRI, a title and a severity. The
  values in its message are there as values, too.
- **A finding says whether its statement is in the input**, in these words and in that graph. A caller must not blame a
  file for a statement that was derived.
- **The rules and shapes of a run do not see its findings**, also if the findings are delivered as facts. A finding can depend on
  something being absent, and a rule that builds on it could take that away.
- **A finding has no proof.** It does not say which statements led to it.
- **The words are in one place**. The engine owns kinds, IRIs, titles and messages, also for the report of the command. A
  message never names an option of the command.
- **The order of the findings depends on the input alone**, not on workers, memory or spilling. In another order,
  they can name other statements. The engine does not sort the input.

### The end of a run

- **A limit is an end, and no error.** The end says which limit it is. What the sink got until then is true, and there can be more.
- **Data is clean only after a complete run** without violations and warnings.
- **Nothing that can become wrong is delivered.** If rules have `NOT` or `GROUP`, the sink gets nothing of a graph before
  the check at the end of that graph ([ADR 0023](0023-running-sparql-rl-rules.md)). A rule that later facts overturned is a finding, and
  the graph then has the conclusions of the other rule sets alone.
- **Dropping the future cancels the run.** The workers stop, and no scratch file is left behind.

### Resources

- **All limits are arguments.** Without them they are those of the command.
- **The memory limit covers everything that the engine holds**, with the batches on their way in and out. No part grows with
  the data beyond it.
- **A caller can forbid scratch files.** The run then ends with a limit when its memory is full.
- **The engine never occupies a thread of the caller's runtime.** It reasons on threads that the run owns.
- **Back-pressure goes both ways.** A sink that waits makes the workers wait, and the source is asked only when there is room.

## Alternatives

- **Run the command from other programs.** Most users of GraphArch do not have it installed, and each call would write and parse a graph
  as text.
- **A store in each program, with the rules of the library.** Each would have a slower evaluation and other findings.
- **Sort the input for the caller.** Every caller would pay for a sort by text that few need.

## Consequences

- A store of the caller's own remains possible with `Rdfs12Closure`, `Reasoner` and `ReasoningStore`, without the complete engine.
- A program that links the engine grows by several MiB.
- A program that has the graph in a store of its own has a second copy in the engine's storage during a run.

[Design](../design/engine-library.md) explains how it works.
