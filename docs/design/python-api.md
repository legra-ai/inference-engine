---
title: Python API
description: The classes of the Python API, what they take and give, and how a run behaves.
permalink: /design/python-api/
parent: Design
nav_order: 23
grapharch:
  subject: urn:inference-engine:docs:python-api-details
---
# Python API

The decisions behind this page are in [ADR 0030](../adr/0030-python-api.md).

```python
from inference_engine import Engine
from rdflib import Graph

graph = Graph().parse("pets.ttl")

result = Engine().run(graph).result()
graph += result.facts
for finding in result.findings:
    print(finding.severity, finding.message)
```

Without arguments it does all that the command does: the rules of OWL 2 RL, the SHACL shapes and rules in the graph, and a
finding for everything that is wrong.

## What a run derives

All arguments of `Engine` have names, and none is required.

| Argument | Contents | Without it |
| --- | --- | --- |
| `profiles` | Names of [ADR 0029](../adr/0029-one-profile-switch.md), as members of `Profile` or as text | The defaults there |
| `rules` | Rules of your own: a `Rules`, or several. `Rules(text)` parses SPARQL 1.2 RL | None |
| `shapes` | An RDFLib graph or statements with shapes that are not data | The shapes in the data |
| `shapes_on` | `"stated"` or `"inferred"` | What the shapes ask for, else `"stated"` |
| `conformance_disallows` | Severities, or `"any"` | Those of SHACL 1.2 |
| `ignore_datatypes`, `numeric_identity`, `same_as`, `include_axioms` | As in the command | As in the command |
| `report_in` | The name of a graph for the validation report, which then comes with the facts | No report among the facts |
| `node_prefix` | How the labels of new blank nodes start | Another one for each run |
| `limits` | A `Limits` with memory, workers, scratch files, facts, steps, rounds and the size of a term | What the machine has, as in ADR 0024 |

```python
Engine(profiles=["rdfs12"])                              # RDFS, and SHACL
Engine(profiles=["no-shacl"])                            # OWL 2 RL, and no SHACL
Engine(profiles=["no-reasoning"], shapes=shapes)         # SHACL alone
Engine(rules=Rules("RULE { ?x <urn:q> ?y } WHERE { ?x <urn:p> ?y }"))
```

- **SHACL is on by default and is switched off by its profile.** An empty `shapes` is no way to say that. It means
  shapes that are apart from the data and have nothing in them, which is nearly always a mistake. So it is an error that
  names `no-shacl`.
- **A wrong argument is an error of the constructor**, not of the first run. That includes rules that do not parse and shapes that cannot
  be used.
- An `Engine` does not change. It can be used any number of times, also by several threads at once.

`Engine.check(graph)` is `run` for findings alone, as `inference-engine check` is. It derives what it needs and gives no
facts.

## Taking the results

`run` and `check` return a `Run`. There is one kind of it, for programs with and without `asyncio`:

| | Blocking | `asyncio` |
| --- | --- | --- |
| Everything at once | `run.result()` | `await run` |
| As it comes | `for item in run:` | `async for item in run:` |

An item is a `Facts`, with a list of facts, or a `Finding`. They come in the order of ADR 0024. The items of a run are taken
once and in one of these ways. A second attempt is an error.

```python
async with Engine().run(graph) as run:
    async for item in run:
        match item:
            case Facts(facts):
                await store.add(facts)
            case Finding():
                log.warning(item.message)
print(run.counts.facts)
```

- **There is one implementation**, the Rust future. A blocking program waits for it, and `asyncio` is woken by it.
- **The engine waits for the program.** Only a bounded number of bytes is on its way, so a slow program does not fill the memory.
- **Leaving stops the run**, also in the middle of a round of the rules, as one round of a large graph can take long. This holds for the end of `with` or `async with`, for `run.close()`, for a cancelled task and for a `Run` that is
  thrown away. The program goes on at once. The threads stop at their next step, and the scratch files are gone.
- **Ctrl-C works** during a blocking wait, and raises `KeyboardInterrupt`.
- **Other Python threads go on.** The engine reasons on threads of its own, without the lock of the interpreter. It takes the lock only to
  read a batch of statements or to make a batch of results.
- **The graph is read in the thread of the caller**, as RDFLib graphs are not safe for several threads. It must not
  change until all of it is read. With `asyncio` it is read in batches, and other tasks run in between.
- **After a `fork`** a `Run` of the parent is an error in the child, as its threads are not there.

`result()` and `await` give a `Result` with `facts`, `findings`, `counts`, `conforms` and `is_clean`. A finding is no exception:
it is what the program asked for.

| | Complete | Complete, with `no-shacl` | After a limit |
| --- | --- | --- | --- |
| `is_clean`: no violation and no warning | `True` or `False` | `True` or `False`, from the rules alone | `False` |
| `conforms`: what `sh:conforms` says | `True` or `False` | `None` | `None` |

## A limit is an exception

A run that reaches a limit raises `LimitReached`. It has the `limit`, the `counts`, and in `partial` the `Result` until then. For a loop
it comes after the last item.

**What `partial` has is true, and the rest of the run could not have changed it.** That a finding is missing says nothing. A graph with a `NOT` or `GROUP`
in its rules gives nothing before its last check has passed, so a fact or finding that a later fact makes wrong never gets out. The results of shapes
come after all graphs, so a run that stopped before has none.

| Exception | When |
| --- | --- |
| `LimitReached` | A limit was reached |
| `StatementRefused` | The engine cannot take a statement |
| `RulesRefused`, `ShapesRefused` | Rules or shapes cannot be used, with the place and the reason |
| `StorageFailed` | The scratch files or a thread failed |
| `EvaluationFailed` | The engine failed in a way that no input should cause |

All are an `InferenceError`. An exception of the program's own source comes through as it is. Shapes in the data that cannot be used are an error for
`check` and a finding for `run`, as in the command.

## Statements and terms

**RDFLib graphs** go in, and the results have the terms of RDFLib:

| In | Facts |
| --- | --- |
| `Graph` | Triples. `graph += result.facts` adds them |
| `Dataset` | Triples with the name of their graph. `dataset.addN(result.facts)` adds them. Each graph is reasoned over by itself |

RDFLib is not a dependency of the package. The API looks for it only if the program has loaded it. `pip install inference-engine[rdflib]` installs a
version that the tests cover.

**Without RDFLib** a source is an iterable of `Triple` or `Quad`, or an async one, and the facts are of the same kind. Their terms are `Iri`, `BlankNode`, `Literal` and
`TripleTerm`. They are immutable, and can be compared, hashed and matched. These have all of RDF 1.2. An async source needs an async way of
taking the results.

- **Blank nodes keep their identity.** A `BNode` of the input is the same `BNode` in the facts and findings, and shapes and data have the same node if RDFLib has.
  A label that N-Triples cannot write is encoded on the way in and decoded on the way out, so no table of labels is needed.
- **New blank nodes are new.** Each run gives them labels with a prefix of its own. The facts often go into the graph of the next run, and with the
  same labels that run would take an old node for one of its own. The command has the same labels for the same input, as its output is a file
  that people compare. A program that needs this gives a `node_prefix`, and then must not put the results of different runs into one graph.
- **Literals are not normalized again.** The text is what the engine has. RDFLib itself reads `01` as `1` unless a program switches that off,
  and the engine then gets `1`.
- **Facts that are no RDF are not given**, such as one with a literal as its subject. The rules use them, and the command leaves them out as well. RDFLib could
  hold them, but could not write them to a file that others can read.
- **What RDFLib cannot hold is an error**, such as a triple term that a rule made. It is not left out in silence. The terms of the
  package have it.

## A finding

| Attribute | Contents |
| --- | --- |
| `kind` | The IRI of the kind, in the Data Quality Ontology or in SHACL |
| `title`, `severity`, `message` | For people, and `Severity.VIOLATION`, `WARNING` or `INFORMATION` |
| `focus`, `path`, `value`, `contradicts` | Terms, or `None`. A path of several steps is a `Path` that can be written as SPARQL does |
| `statement`, `is_stated` | The triple that shows the problem, and whether the input has it |
| `hidden` | Terms with the problem that the statement does not show: `EqualTerms` with the two that it makes equal, `HiddenLiteral` with a literal inside a triple term, or `None` |
| `graph` | The name of the graph, or `None` for the default graph |
| `details` | What the message is made of, in a class for each sort: `ShapeDetails` has the shape, its messages and how often it counts |

`kind` is an IRI and not an enumeration, as shapes graphs declare kinds of their own and new versions add more.
The attributes follow the `Finding` of Rust.

## Types

The package has complete type information. `run` of an RDFLib graph gives a `Run[RdflibTriple]`, and that of `Quad` a `Run[Quad]`. `mypy --strict` and `pyright`
check the tests and the examples.

## Names of profiles, and the command

`profiles()` gives the names that `profiles=` takes. `compile_profile()` shows the rules of a set and runs nothing.

The package also has the command. That is the way for files, as it reads and writes them without making a Python
object of each term.

## Time

Most of the time of a run that keeps all facts in RDFLib goes into the RDFLib graph that takes them. An API in the process
does not change that, so such a program gains only a part of the time. One that only checks, or that takes the
facts as they come, does not need that graph at all.
