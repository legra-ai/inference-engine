---
title: Datatype errors
permalink: /architecture/datatype-errors/
nav_order: 26
grapharch:
  subject: urn:inference-engine:docs:datatype-errors
---
# ADR 0012: Datatype errors

## Context

One literal such as `"abc"^^xsd:integer` makes a graph inconsistent when `xsd:integer` is in the datatype map. RDF
semantics then entails everything, and `Rdfs12Closure::run` rightly refuses to give a closure. Real data has such
literals. People who run the command want the closure of the rest of their data and a list of the errors.

## Decision

- **There are two procedures, and they are not mixed.** `Rdfs12Closure::run` and the entailment procedures follow the
  standard, and an inconsistent graph has the outcome `Inconsistent`. `Rdfs12Closure::run_tolerant` computes a closure
  of such a graph and hands each conflict to a sink as an `Rdfs12Finding`. It is a repair, not an entailment decision.
- **The command is tolerant by default.** `--strict` selects `run`: the command prints the contradictions that `run`
  reports, and exits with status 1.
- **The input is never changed.** Every asserted triple is in the output, a false one too. Only consequences are
  withheld.
- **What is withheld is false in every interpretation that recognizes the datatype map**, whatever else the graph says.
  The closure does not derive such a statement, and if one is asserted, the rules do not read it. Everything else that
  follows is kept.
- **Nothing is guessed.** If a resource is in datatypes without a common value, no single typing is known to be the wrong
  one, so all of them stay. A datatype is added only if some consistent subset of the typings entails it.
- **Facts that contradict each other by an inconsistency rule of OWL 2 RL withhold nothing**
  ([ADR 0017](0017-owl2-rl-beyond-the-relational-core.md)). All of them stay, and so does what follows from them. Each
  match is a finding, and with `--strict` the first one ends the run.
- **A consistent graph has the same closure in both procedures.** The result never depends on the order of rules or rows.
- **A literal that exceeds a bound of the interpreter is unchecked**, which is no evidence of an error. It is a finding
  of its own kind. With `--strict` it is a failure, because the consistency of its graph is unknown.
- **No finding is lost or capped.** A sink receives findings one at a time, and the closure waits for it. A sink can receive
  one more than once; the command reports each distinct one once.
- **A completed run exits with status 0, also with findings**, so a pipeline continues. The summary on stderr counts them
  by kind, with `--quiet` too. A caller that has to stop at an error uses `--strict`, or
  [`check`](0019-check-command.md) for a report of every error.

## Alternatives

- **To stop at the first error by default.** One wrong literal would keep people from all other results.
- **To drop one of several typings that exclude each other.** Which one is wrong is a guess. To drop all of them would lose
  facts that are probably right.
- **To add every datatype that contains the remaining values, as for a consistent resource.** Without a possible value
  those are all datatypes.

## Consequences

- A derived statement about an ordinary resource can be wrong if the asserted statements that support it are.
- A script that has to fail on bad data says so, with `--strict` or `check`.
- Each derived typing is tested against the datatype map, which costs a comparison for most of them.

[Design](../design/datatype-errors.md) says for each kind of error what is withheld and what is kept.
