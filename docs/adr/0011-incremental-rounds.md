---
title: Rounds over added triples
permalink: /architecture/incremental-rounds/
nav_order: 25
grapharch:
  subject: urn:inference-engine:docs:incremental-rounds
---
# ADR 0011: Rounds over added triples

## Context

A `Reasoner` repeats its rules until a round adds nothing. If each round applied every rule to the whole store, the last
round, which only proves that nothing is missing, would repeat all the work of the earlier ones. The RDFS closure runs
the rules several times, so it would pay for this each time.

## Decision

- **Evaluation is semi-naive.** The first round applies every rule to the whole view. A later round looks only for
  matches that have at least one fact that the previous round added.
- **A round derives the same new facts as one over the whole store**, and a closure needs the same number of rounds. The
  way of evaluation never changes a result.
- **The RDFS closure continues from the fixpoint of its previous run of the rules**, and does not start again.
- **The store decides whether it can tell what was added.** `TripleSource::scan_added` gives the facts that an earlier
  snapshot does not have. Its default answer is that the source cannot tell, and the round then reads the whole view.
  A store that does answer has to be exact.
- **Added facts stay in storage.** The engine never collects them in memory.
- **A rule is left out only by an exact test.** There are two: a premise has no row among those that it reads, or the
  conclusion is equal to one of the premises. Neither remembers anything between rounds, and neither looks at the kind
  of a graph, because data can change the schema.
- **A proof has its premises in the order of the shared rule definition**, and uses only facts of earlier rounds. If a
  fact has several proofs, which one is recorded is not promised.

These rules hold for the joins of the library, over a store of any kind, and for the command, which applies whole
rounds to its own sorted runs ([ADR 0015](0015-sorted-column-runs.md)).

## Alternatives

- **Every rule over the whole store in each round.** It is simpler, and repeats all earlier work in every round.

## Consequences

- A long chain of consequences costs work for what each round adds, and not for all facts in each round.
- A caller's store works without `scan_added`, and gets much faster with it.
- A store has to keep its rows apart by when they were added, for as long as a round needs that.

[Design](../design/rounds.md) explains how it works, and why nothing is missed.
