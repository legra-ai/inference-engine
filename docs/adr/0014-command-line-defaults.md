---
title: Command-line defaults
permalink: /architecture/command-line-defaults/
nav_order: 28
grapharch:
  subject: urn:inference-engine:docs:command-line-defaults
---
# ADR 0014: Command-line defaults

## Context

The command should give the most useful result without options. That someone wants less is an exception, and that person
can say so. A default that ignored datatypes would never check the data.

The complete closure of a graph, however, is mostly about RDFS itself: it has hundreds of triples that are the same for
every input, even for an empty one.

## Decision

### Everything that adds something is on

- **The default is OWL 2 RL with the closure of RDFS**, all its rules and checks. A selection by name replaces the default
  of its own group and no other ([ADR 0029](0029-one-profile-switch.md)). This is safe because a data error does not end
  a run ([ADR 0012](0012-datatype-errors.md)).
- **Every datatype that the engine supports is recognized.** `--ignore-datatype` leaves out one, or `all` optional ones. A
  literal of an ignored datatype stays in the output, has no known value and is not checked. RDF requires `xsd:string`,
  `rdf:langString` and `rdf:dirLangString`, so these cannot be ignored. A run without the closure of RDFS has no
  datatypes and refuses the option.
- **The report on the quality of the data is on**, and options can only switch it off
  ([ADR 0013](0013-run-metadata.md)).
- **Equal terms are written in the linked form**, which stays close to the size of the input
  ([ADR 0017](0017-owl2-rl-beyond-the-relational-core.md)).
- **`Engine` in the library has the same defaults** ([ADR 0024](0024-the-engine-as-a-library.md)). The procedures for a
  caller's own store have no default datatypes: the caller selects each optional one.

### The output leaves out what holds in every graph

- An inferred triple is left out if it is in the closure of the empty graph under the same datatypes, or if it names a
  blank node that the closure added for a class that must have a member.
- Such triples are still used for reasoning, an asserted triple is always kept, and stderr has the number left out.
  `--include-axioms` writes them.
- The engine derives these triples with its rules. The source code has no list of them.
- A graph is closed under the datatypes that it mentions and those with consequences for them. This changes no triple
  about a term of the graph. With `--include-axioms` every recognized datatype counts.

### Input does not fail for its size

- **There is no default limit on input, work, inferred facts, scratch or output.** A run always ends, since a finite
  graph has a finite closure. An option sets each limit, for those who run input that they do not trust.
- **The size of a term and the depth of triple terms have a default limit**, since memory depends on them and the size of
  ordinary input does not.
- **Scratch files never fill the disk of the user.** A run stops with an error while a reserve is still free.
- **Memory is limited to a part of what the machine or container has**, and scratch files are used beyond that
  ([ADR 0015](0015-sorted-column-runs.md)).

## Alternatives

- **A small set of RDFS rules as the default.** It costs less time, ignores datatypes, and never says that data is wrong.
- **To write the complete closure.** Hundreds of triples that say nothing about the input would hide those that do.
- **Every datatype for every graph.** The axioms of the datatypes would dominate the time for many small graphs.
- **A fixed limit on scratch.** It would stop runs that have room, and let others fill a small disk.

## Consequences

- The default costs more time than a smaller selection of rules, which stays available.
- An empty input gives metadata only.
- A graph can say something of every datatype, such as that `rdfs:Datatype` is a subclass of `ex:Thing`. The output then
  has that conclusion only for the datatypes that the graph concerns.

[The command line](../cli.md) describes the options. [Design](../design/storage.md#many-small-graphs)
explains how the triples that hold in every graph are found.
