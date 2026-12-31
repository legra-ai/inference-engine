---
title: Engine library
description: How a run inside another program exchanges statements and findings, orders them, ends and uses the machine.
permalink: /design/engine-library/
parent: Design
nav_order: 18
grapharch:
  subject: urn:inference-engine:docs:engine-library-design
---
# How the engine runs inside another program

[ADR 0024](../adr/0024-the-engine-as-a-library.md) has the rules for this interface, and
[Rust library](../library.md#run-the-complete-engine) shows how to use it. The
[API documentation](https://docs.rs/inference-engine/latest/inference_engine/engine/) lists every type. This page
explains what happens inside a run.

## From the source to the sink

`Engine::run` starts one thread for the run. It has a runtime of its own, with a thread for each worker. The source and the
sink are polled in the task of the caller, so the engine also works in a runtime with a single thread.

| Way | What goes together | How much waits |
| --- | --- | --- |
| Statements in | Up to 8,192 statements or about 4 MiB of text, however few or many the source gives | One part |
| Facts out | About 256 KiB | Two parts |

The engine reserves the place for a part before it asks the source for more. If it reaches a limit while the source
waits, it stops asking. A sink that waits fills the queue, and then the workers wait.

The parsers of the command write into the store directly, without a `Quad` for each statement in between. The rest of the run is
the same. The command passes on the graphs in which an earlier run describes itself. The runner has no such graphs, and
reasons over all.

If the future is dropped, the thread of the run sees that its other end is gone, and ends. Scratch files have no name in the
file system, so none is left behind, even if the process is killed.

## What a finding has

| Part | Contents |
| --- | --- |
| kind | A problem of a closed list, a constraint of a shape, shapes or rules that are not used, a rule that later facts overturned, or a note about the check. The IRI is one of the [Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md), or of SHACL where that has one. |
| message | One or two sentences about this finding. |
| details | What the message is made of, as values: the datatypes, or for statements without effect the count and the reason. |
| focus, path, value | As in the validation report, each if there is one. |
| contradicts | The class, property, restriction or assertion that the statement contradicts, if there is one. |
| statement | The triple that shows the problem, if there is one, and whether the input has that triple in that graph. |
| hidden | Terms with the problem that the statement does not show: the two that it makes equal, or a literal inside a triple term. |
| graph | The graph that was checked. |

- **Stated or not.** The engine knows the rows of the input, so it answers this when it delivers the finding. A triple
  that has another name of an equal term is not stated: no source has it in these words.
- **Results of shapes** have the constraint component and the severity of the shape. The details have the node of the shape, all
  of its messages and how often SHACL counts the result.
- **Statements without effect** ([ADR 0020](../adr/0020-statements-without-effect.md)) are one finding for each term, reason and
  graph, with a count. The focus is the subject of the first such statement and the value is the term. There is no path and no
  statement, and all that are counted are in the input.
- **Personal data** in the metadata of a run is a finding of the command about its own output, so it is not one of the
  kinds here.

`Engine::report_in` gives the findings to the sink as facts, too: a validation report in the graph that the caller names. The sink
still gets each finding as a value. A result that SHACL counts several times is one finding, and is in the report
[as often](shacl-validation.md#repeated-results).

## Order

The sink gets nothing before the source is read to its end. Then come

1. for each graph, the default graph first, its facts and its problems. The problems are sorted by kind and then by statement. A
   rule that later facts overturned comes after them;
2. shapes and rules that are not used, and then the results of shapes;
3. statements without effect, sorted by term, reason and graph.

Terms sort by their first occurrence in the input. The number of workers, the memory and spilling change nothing in this, with one
exception: a contradiction among more equal terms than fit in memory is reported as a kind of its own.

The order of the input does change something. In a test with 3,000 random statements, runs over the same lines in
another order differed in two ways:

- For a contradiction with two equal sides, such as membership of two disjoint classes, either side can be the value and the
  other the one it contradicts. The problem is the same.
- If several equalities contradict each other, another of them can be left out. The findings then name other
  statements, and can differ in number ([ADR 0017](../adr/0017-owl2-rl-beyond-the-relational-core.md)).

## How a run ends

| End | Meaning |
| --- | --- |
| `RunEnd::Complete` | Everything was derived and checked. Has the counts. |
| `RunEnd::Limit` | A limit was reached, and which one. Has the counts so far. |
| `Err(EngineError)` | The source, the sink or the scratch storage failed, or a statement, a rule or the shapes are refused. |

**Without `NOT` and `GROUP`**, rules only add facts. A violation is then about facts that hold, so it stays true when a run
stops early. A run that reaches a limit delivers the problems that it has found in the current graph until then. It has no
results of shapes and no statements without effect that were still to come, as their counts would be wrong.

**With `NOT` or `GROUP`**, a later fact can make an earlier conclusion wrong, and only the check at the end of a graph finds that
([ADR 0023](../adr/0023-running-sparql-rl-rules.md)). So a graph that has not passed the check delivers nothing at a limit. A limit
can also be reached while the facts of a graph are delivered; those that the sink got are true. If a conclusion did become
wrong, the finding has the rule, its place and the facts, and the graph has the facts and findings of the named rules alone.

Information does not make data unclean. `Complete` does not mean that every OWL statement had an effect:
[ADR 0020](../adr/0020-statements-without-effect.md) says which ones a run can tell.

## Resources

| Limit | If not given |
| --- | --- |
| memory | A part of what the machine or container has |
| workers | As many as the memory and the machine allow |
| scratch folder | The temporary folder of the system |
| scratch bytes, inferred facts, work steps, rounds | None |
| bytes of a term, nesting of triple terms | 16 MiB, 64 levels |

The memory limit does not include what the host has in use. A run without scratch files uses three quarters of its budget at
most, like the command when no folder is usable, and then ends with `Limit::Memory`.

## Dependencies and size

The feature `cli` implies `engine`. The engine needs `chrono`, `fs4`, `rdf-line-codec` for the text of terms in the dictionary,
`sort-governor`, `tempfile`, `tokio` and, outside Linux, `sysinfo`.

Machine code of version 0.1.53 for macOS on arm64, from the symbols of the release build:

| Part | MiB |
| --- | --- |
| The store, with the rules and joins compiled into it | 4.0 |
| The rest of the library | 0.8 |
| `sysinfo` and `fs4` | less than 0.1 |
| The rest of the command | 1.8 |

A small release program for the same machine grows by 8.3 MiB when it uses the engine, tables included. The executable of
GraphArch 0.3.14 has 153 MiB, so that is about 5%, and less where it has the same dependencies. The whole command, with
parsers and Git, has 12.7 MiB.

In that small program, a graph of 310,000 statements with 751,129 inferred facts takes 1.2 s from the file to the last fact, of
which 0.3 s is reading the file. The command takes 0.9 s. With a limit of 200 MiB both use about 70 MB.

rdflib-turbo needs the facts in its own transaction, and little memory beside its own copy of the graph. The runner makes
a copy in its scratch storage, and whether that is good enough has to be measured there.

## How it is verified

- For every fixture of the command tests and for generated graphs, the runner and `inference-engine check` have equal
  findings in the same order. The same holds with one worker and many, and with little memory and much.
- Batches of one statement and of many have the same result.
- While a sink waits for a long time, memory stays within the limit and the source is not read on.
- In a runtime with one thread, another task still makes progress during a run.
- Every limit gives its own `Limit`, after the problems that were found until then. One that is reached while reading gives no
  statements without effect.
- With a `NOT` that a later fact makes wrong, the sink gets a finding, and for that graph the facts and findings of the named
  rules alone. With a limit in such a run, it gets nothing of the graph that was not finished.
- If the future is dropped while reading, deriving or delivering, the threads end and the scratch files are gone.
- An error of the source and one of the sink come back as such.
- A finding is stated for a triple of the input, and not for a derived one or one with another name of an equal term.
- The feature builds without `cli`, and the dependencies of `cli` are then absent.
