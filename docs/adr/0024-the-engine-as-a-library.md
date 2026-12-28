---
title: The engine as a library
permalink: /architecture/engine-library/
nav_order: 38
grapharch:
  subject: urn:inference-engine:docs:engine-library
---
# ADR 0024: The engine as a library

Status: Accepted. Steps 1 to 4 are done.

## Context

The command has the complete engine: the store that spills to disk, the bulk joins, equality
with representatives, and the findings with their names and messages. All of it was in `src/cli`,
behind the feature `cli`. A program that links the library gets the rules and the executor, and
has to bring its own `ReasoningStore`. It would then have a second evaluation next to that of the
command, slower and with findings that can differ.

Three programs need the complete engine inside their own process:

| Program | Statements in | Out |
| --- | --- | --- |
| GraphArch, which checks the RDF it documents during a build | from its store | findings |
| A Python API | a graph | facts and findings |
| rdflib-turbo | from its store | facts |

Running the command instead is no answer. GraphArch is one executable, and most of its users do
not have `inference-engine` installed. The other two would write a graph as text and parse the
result for every call.

## Decision

A public module `engine`, behind a feature of the same name, has one runner. It reads statements
from a source and gives facts and findings to a sink. The command has the same store, evaluation and
findings. Its parsers write into the store directly, without a `Quad` for each statement in between.
So there is one evaluation and [ADR 0019](0019-check-command.md) holds for everyone: the same input,
rules and limits have the same findings.

The API is experimental. It can change in any release, and the documentation of the module says so.

### The interface

This is the shape. Names can still change in review of the code.

```rust
pub struct Engine { /* rules, limits, what to deliver */ }

impl Engine {
    pub async fn run<I: StatementSource, O: ResultSink>(
        &self,
        source: I,
        sink: &mut O,
    ) -> Result<RunEnd, EngineError<I::Error, O::Error>>;
}

pub trait StatementSource: Send {
    type Error: std::error::Error + Send + Sync + 'static;
    /// The next statements, or `None` at the end.
    fn next(&mut self)
        -> impl Future<Output = Result<Option<Vec<Quad>>, Self::Error>> + Send;
}

pub trait ResultSink: Send {
    type Error: std::error::Error + Send + Sync + 'static;
    /// Facts that the run inferred. Not called for a check.
    fn facts(&mut self, facts: Vec<Quad>)
        -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn finding(&mut self, finding: Finding)
        -> impl Future<Output = Result<(), Self::Error>> + Send;
}
```

- **Statements** are the `Quad` of `rdf-structural-model`, in and out. The API has no type of a
  parser and no text form of a statement. The source decides how many come at a time; the engine
  takes a batch apart before it asks for the next.
- **Blank nodes** are the same node if they have the same scope and label. A caller that reads
  several documents gives each a scope. Nodes that the engine makes have a scope that belongs to
  the engine. Two runs can make different nodes with one label, so a run refuses input with
  its own scope, and a caller that chains runs gives each another one.
- **Graphs** are reasoned over one by one, as in the command. A contradiction between two graphs
  is only found if the caller gives both as one graph. The command passes on the graphs in which an
  earlier run describes itself; the runner has no such graphs, and reasons over all.
- **Rules** are named sets, rule files (`sparql_rl::ExecutableRuleSet`), or both, as with `--rules`.
  How numbers are compared, which datatypes are ignored and how the output has equal terms are part
  of `Engine` too, with the defaults of the command.
- **What to deliver** is part of `Engine`: findings alone, or facts as well. Without facts, the
  run resolves none to text, as `check` does.

### A finding

| Part | Contents |
| --- | --- |
| kind | A problem of a closed list, a constraint of a shape, or statements without effect, with IRI, title and severity: violation, warning or information. The IRI is one of the [Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md), or of SHACL where that has one. |
| message | A sentence about this finding. |
| details | What the message is made of, as values: the datatypes, or for a statement without effect the count and the reason. |
| focus, path, value | As in the validation report, each if there is one. |
| contradicts | The class, property, restriction or assertion that the statement contradicts, if there is one. |
| statement | The triple that shows the problem, if there is one, and whether the input has that triple in that graph. |
| graph | The graph, if it has a name. |

**Stated or not.** A caller such as GraphArch wants to name the file that a problem comes from.
A triple that the input has can be looked up there. One that was derived, or that has another
name of an equal term, cannot, and naming a file would then blame it for something it does not say.
The engine knows the rows of the input, so it answers this when it delivers the finding.

**Shapes** ([ADR 0025](0025-shacl-validation.md)) among the statements are used, as by the command,
or `Engine::shapes` gives them apart from the data. Their results are findings too. The kind has the
constraint component and the severity that the shape gives it; the details have the node of the
shape, all of its messages and how often SHACL counts the result. They come after the findings of
the rules, as in the report of the command.

**Findings as facts.** The command writes its findings into the output, as a validation report in a
graph of its own. `Engine::report_in` has the same for the library: the statements of the report go
to the sink with the facts, in the graph that the caller names, and the sink still gets each
finding as a value. A result that SHACL counts several times is one finding, and is in the report as
often ([ADR 0028](0028-shacl-reports.md)). The rules of the run do not see them. A finding can depend on something being
absent, and rules that build on findings could then take away what the finding is about. A second
run over the results sees them.

**Statements without effect** ([ADR 0020](0020-statements-without-effect.md)) are one finding for
each term, reason and graph, with a count. The focus is the subject of the first such statement and
the value is the term. There is no path and no statement, and all that are counted are in the input.

**Personal data** in the metadata of a run is a finding of the command, about its own output. It
stays in `cli` and is not one of the kinds here.

**No proofs.** The engine keeps none, so a finding does not say which statements led to it.

**One place for the words.** Kinds, IRIs, titles and the texts of messages are in one module, which the report
and the summary of the command use too. A message does not name an option of the command, such as
`--max-memory`; the command adds that itself.

### Order

Problems come first, sorted by graph, then kind, then statement. Statements without effect come
after all of them, sorted by term, reason and graph. Terms sort by their first occurrence
in the input. The number of workers, the memory and spilling change nothing in this, except that a
contradiction among more equal terms than fit in memory is reported as a kind of its own.

The order of the input does change something. In a test with 3,000 random statements, runs over
the same lines in another order differed in two ways:

- For a contradiction with two equal sides, such as membership of two disjoint classes, either
  side can be the value and the other the one it contradicts. The problem is the same.
- If several equalities contradict each other, another of them can be left out, and the findings then
  name other statements, and can differ in number
  ([ADR 0017](0017-owl2-rl-beyond-the-relational-core.md)).

So a caller that needs the same findings each time gives the statements in a fixed order. The
engine does not sort them: that would cost every caller a sort by text that few need.

### How a run ends

| End | Meaning |
| --- | --- |
| `RunEnd::Complete` | Everything was derived and checked. Has the counts. |
| `RunEnd::Limit(limit)` | A limit was reached, and which one. Has the counts so far. |
| `Err(EngineError)` | The source, the sink or the scratch storage failed, a statement is refused, or a `NOT` or group became wrong. Says which. |

Without `NOT` and `GROUP`, rules only add facts. A violation is then about facts that hold, so it
stays true when a run stops early. A run that reaches a
limit therefore delivers the problems that it has found until then, and the end says that there can be
more. The same holds for facts. Statements without effect are only delivered if all input was read,
since their counts would be wrong otherwise.

**With `NOT` or `GROUP`** in a rule file, a later fact can make an earlier conclusion wrong, and only
the check at the end of a graph finds that ([ADR 0023](0023-running-sparql-rl-rules.md)). For such a
run:

- No fact and no finding of a graph goes to the sink before the graph has passed that check.
- `RunEnd::Limit` delivers nothing for a graph that has not passed that check. A limit can also be
  reached while the facts of a graph are delivered; those that the sink got are true.
- A `NOT` or group that became wrong is an `EngineError` of its own, with the rule, its line and the
  fact.

A caller must not take a run without violations and warnings as clean unless its end is
`Complete`. Information does not make data unclean. `Complete` does not mean that every OWL
statement had an effect: ADR 0020 says which ones a run can tell.

The limits in the store are errors with only a text today. They become values of their own type.
The command still ends with status 2 when one is reached.

**Cancelling** is dropping the future. The workers stop at their next step and the memory is
freed. Scratch files have no name in the file system, so none is left behind, even if the process
is killed.

### Resources

An embedded engine shares the machine with its host, so its limits are arguments:

| Limit | If not given |
| --- | --- |
| memory | a part of what the machine or container has, as in the command |
| workers | as many as the memory and the machine allow |
| scratch folder | the temporary folder of the system |
| scratch bytes, inferred facts, work steps, bytes of a term | as in the command |

- **Memory** includes everything the engine holds, the batches on their way in and out too. It
  does not include what the host has in use. No part of it grows with the data beyond this limit.
- **Without scratch files.** A caller can forbid them. The run then has only its memory, and ends
  with `Limit` when that is full. It then uses three quarters of its budget at most, like the command
  when no folder is usable.
- **Threads.** The reasoning runs on threads that the run owns. Source and sink are polled in the
  caller's task, so the engine never occupies a thread of the caller's runtime, and works with one
  that has a single thread.
- **Back-pressure** goes both ways, through queues of a fixed size in bytes. A sink that waits
  makes the workers wait. The engine asks for statements only when it has room for them.

### Dependencies

The feature `cli` implies `engine`. The parsers, the serializers, the command line, Git, and the
metadata of a run stay in `cli`.

The feature needs `sort-governor`, `tempfile`, `tokio`, `fs4`, `rdf-line-codec` for the text of terms
in the dictionary and, outside Linux, `sysinfo`. GraphArch has the first three already.

Measured on 0.1.53 for macOS on arm64, from the symbols of the release build, in MiB of machine
code:

| Part | Size |
| --- | --- |
| the store, with the rules and joins compiled into it | 4.0 |
| the rest of the library | 0.8 |
| `sysinfo` and `fs4` | less than 0.1 |
| the rest of the command | 1.8 |

From this, the feature was expected to add 6 to 7 MiB. With step 4 done, a small release program for
the same machine grows by 8.3 MiB when it uses the engine, tables included. The GraphArch 0.3.14
executable has 153 MiB, so that is about 5%, and less where GraphArch has the same dependencies. The
whole command, with parsers and Git, has 12.7 MiB.

In that program, a graph of 310,000 statements with 751,129 inferred facts takes 1.2 s from the file
to the last fact, of which 0.3 s is reading the file. The command takes 0.9 s. With a limit of
200 MiB both use about 70 MB.

### Steps

1. The first changes to the store that are in progress land: negation in rule files
   ([ADR 0023](0023-running-sparql-rl-rules.md)), and codecs of our own in place of `oxrdf` and
   `oxrdfio`. Done.
2. The store and the findings move out of `src/cli`, in a change that does nothing else. Done:
   they are in `src/engine`. The store gets its settings as values and gives facts to a trait, so
   it knows no option, format or metadata. The module stays private, and behind `cli`, until the
   runner is there.
3. The evaluation moves too: the RDFS closure, the plan of the rules, and the order of the graphs.
   It has typed errors, and prints nothing. Done.
4. The feature `engine`, the runner, its limits and the end of a run. Done. The report of the command
   gets its texts from the same place next.
5. GraphArch uses it with findings alone. The Python API and rdflib-turbo follow, each with a
   design of its own.

## Tests

- For every fixture of the command tests and for generated graphs, the runner and
  `inference-engine check` have equal findings, in the same order.
- The same with 1 worker and many, and with little memory and much.
- Batches of one statement and of many have the same result.
- A sink that waits for a long time: memory stays within the limit, and the source is not read on.
- A run in a runtime with one thread, in which another task still makes progress.
- Every limit gives its own `Limit`, after the problems that were found until then. One that is
  reached while reading gives no statements without effect.
- With a `NOT` that a later fact makes wrong, the sink gets a finding, and for that graph the facts and
  findings of the named rules alone. With a limit in such a run, it got nothing of the graph that was not finished.
- The future is dropped while reading, while deriving and while delivering: the threads end, the
  scratch files are gone.
- An error of the source and one of the sink come back as such.
- `stated` is true for a triple of the input, and false for a derived one and for one with another
  name of an equal term.
- The feature builds without `cli`, and the dependencies of `cli` are then absent.

## Consequences

- The command keeps its output, options and exit statuses.
- `Rdfs12Closure`, `Reasoner` and `ReasoningStore` stay, for callers with a store of their own.
- rdflib-turbo needs the facts back in its own transaction, and little memory beside its own copy
  of the graph. This runner makes a copy in its scratch storage. Whether that is good enough is
  measured there first.
