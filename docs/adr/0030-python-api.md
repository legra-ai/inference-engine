---
title: The Python API
permalink: /architecture/python-api/
nav_order: 44
grapharch:
  subject: urn:inference-engine:docs:python-api-design
---
# ADR 0030: The Python API

## Context

A Python program that works with RDF has its graph in memory, most often as an [RDFLib](https://rdflib.readthedocs.io/)
graph. It wants to know what follows from the graph and what is wrong with it, and to go on with the answer.

Starting the command for that has a price. The program has to read the findings back from a report in RDF. Blank nodes get other
names, so that adding the facts to the same graph gives one node twice. The graph is written as text and parsed again for each
call. And every program needs the same code for the process, its errors and its limits.

## Decision

**The Python package runs the complete engine in the process of the program.** Its class `Engine` is a binding of the Rust
`Engine` of [ADR 0024](0024-the-engine-as-a-library.md). It has the same defaults and no evaluation of its own, so it
must have the same facts and findings as the command for the same input.

**Everything is on by default**: OWL 2 RL, SHACL and all findings. The names of
[ADR 0029](0029-one-profile-switch.md) select less or something else. An argument that cannot be used is an error when the engine is
made, not when it runs.

**One `Run` serves blocking programs and `asyncio`**, all at once or as results come. There is one implementation, the Rust future. Rust has
no blocking form, as a Rust program can block on a future itself. A Python program cannot do so where a loop already
runs, as in a notebook, and RDFLib has only blocking calls.

**The engine is a good guest in the process of somebody else.**

- It reasons without the lock of the interpreter, so other Python threads go on.
- It reads the graph in the thread of the caller, as RDFLib graphs are not safe for several threads.
- It waits for a slow program instead of filling the memory.
- Leaving a run ends its threads and removes its scratch files, also in the middle of a round. Ctrl-C works.

**Half a result never looks like a whole one.** A run that reaches a limit raises an exception, which has the results until then. They are
true, and are never called clean or conforming. A run without SHACL says nothing about conformance. A finding is no
exception: it is what the program asked for.

**Results fit the graph that they come from.**

- RDFLib graphs give results with the terms of RDFLib. RDFLib is not a dependency: other programs use the immutable terms of
  the package, which have all of RDF 1.2.
- A blank node of the input is the same node in the results. New blank nodes have other labels in each run, as the facts often go into
  the graph of the next run. A program that needs the same labels each time can ask for them.
- Facts that are no RDF, such as one with a literal as its subject, are not given. What RDFLib cannot hold is an error, and is
  not left out in silence.

**pyshacl-turbo and owlrl-turbo do not use this API.** They reach the engine in Rust through rdflib-turbo, and have the results and the
calls of the packages that they replace. A graph of rdflib-turbo is an RDFLib graph, and works here as such.

The API is experimental, as the one in Rust is, and its documentation says so.

## Alternatives

- **A function `infer(graph)`.** It is shorter for the first example, and gets a dozen arguments after it. The rules and shapes would also be parsed for each call.
- **`run` and `run_async`.** Two names for everything, and an API that has to be tested twice.
- **Only `asyncio`.** Every program with RDFLib would need `asyncio.run`, which fails in a notebook.
- **Facts straight into the graph.** The usual case would be one word shorter, but a program could no longer tell what was inferred, and a limit would leave a
  graph that is half done.
- **Terms of RDFLib only.** It has no triple terms, and a program with its own storage would have to install it.
- **A wrapper in Python around the command.** It keeps all of these problems, and hides them.

## Consequences

- A Python program can reason, check and use the findings in its own process.
- An evaluation in the process shares its memory with the program. The default limit follows from what the machine has, and does not know
  how large the graph of the program is. The guide says when to set one.
- A failure of the machine code ends the whole program, and not only a command that it started. Those who do not want that
  can still start the command.

[Python API](../design/python-api.md) has the classes, and how a run behaves.
