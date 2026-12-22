---
title: Command-line defaults
permalink: /architecture/command-line-defaults/
nav_order: 28
grapharch:
  subject: urn:inference-engine:docs:command-line-defaults
---
# ADR 0014: Command-line defaults

Status: Accepted

## Context

The command should give the most useful result without options. It is an exception
that someone wants less, and that person can say so. With the `rdfs-core` profile
as the default, a bare run ignored datatypes and never checked the data.

The complete closure of a graph, however, is mostly about RDFS itself. The closure
of the empty graph has 180 RDF triples, and 750 with every datatype. They are the
same for every input.

## Decision

### Profile and datatypes

`rdfs` is the default profile and recognizes every datatype that the engine
supports. This is safe because a data error no longer ends the run
([ADR 0012](0012-datatype-errors.md)).

Beside `rdfs`, a run without `--rules` has the blocks `owl-relational`, `owl-equality`
and `owl-consistency`; [ADR 0017](0017-owl2-rl-beyond-the-relational-core.md) states which blocks
are in the default, and why its form of the output, `--same-as linked`, stays close to
the size of the input. An input that uses none of their vocabulary has the output of
`rdfs` and what follows for classes and properties in general, such as that each is
equivalent to itself.

`--ignore-datatype <DATATYPE>` leaves one datatype out of the map and can be
repeated; `all` leaves out every optional one. A literal of an ignored datatype
stays in the output, has no known value and is not checked. RDF requires
`xsd:string`, `rdf:langString` and `rdf:dirLangString`, so these are refused.
The other profiles have no datatypes and refuse the option.

The library is unchanged: its callers still select every datatype explicitly.

### Triples that hold in every graph

By default the output leaves out an inferred triple if it

- is in the closure of the empty graph under the same datatypes. The axioms of
  one `rdf:_n` count as those of any other; or
- names a blank node that the closure added for a class that must have a member.

They are still used for reasoning, and an asserted triple is always kept. The
summary on stderr has the number left out. `--include-axioms` writes them. An
empty input therefore gives metadata only.

The command finds these triples by closing the empty graph first, with the same
rules. There is no list of them in the source code. The result is at most 4096
triples and is kept in memory.

### Datatypes that a graph does not mention

A datatype has axioms of its own, some 15 triples for each. Deriving all of them
for every named graph would dominate the time for many small graphs. The map for
one graph therefore has only the datatypes that it mentions, and every datatype
that contains the common values of some of these. For `xsd:byte` those are
`xsd:short`, `xsd:int`, `xsd:long`, `xsd:integer` and `xsd:decimal`.

This changes no triple about a term of the graph. A graph can say something of
every datatype, for example that `rdfs:Datatype` is a subclass of `ex:Thing`. The
output then has `xsd:byte rdf:type ex:Thing` only if the graph concerns
`xsd:byte`. With `--include-axioms`, every graph is closed under every recognized
datatype.

### Limits

A valid input must not fail for its size alone. A run always ends, since a finite
graph has a finite closure. By default there is therefore no limit on input, work,
inferred facts, scratch or output. An option sets each of them, for those who run
input they do not trust.

Two limits have a default, since memory depends on them and the size of ordinary
input does not: 16 MiB for a term and depth 64 for triple terms. A line of
N-Triples or N-Quads can have 16 times the bytes of a term.

Scratch must not fill the disk of the user. After every 64 MiB written, the command
looks at the free space of the scratch volume. It stops with an error if less than
5% is free, or less than 10 GiB on a volume of more than 200 GiB. A fixed limit
would stop runs that have room and allow others to fill a small disk.

Memory is limited by default to a part of what the machine or container has, and
scratch files are used beyond that ([ADR 0015](0015-sorted-column-runs.md)).

## Consequences

- The default costs more time than `rdfs-core`, which stays selectable.
- `tests/cli_defaults.rs` compares both outputs for generated graphs: apart from
  the triples described here, they are equal.
