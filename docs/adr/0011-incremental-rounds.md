---
title: Rounds over added triples
permalink: /architecture/incremental-rounds/
nav_order: 25
grapharch:
  subject: urn:inference-engine:docs:incremental-rounds
---
# ADR 0011: Rounds over added triples

Status: Accepted

## Context

A `Reasoner` repeats its rules until a round adds nothing. Each round applied
every rule to the whole store, so the last round, which only proves that nothing
is missing, repeated all the work of the earlier ones. The `rdfs` profile runs the
rules several times, each time from the start.

## Decision

Evaluation is semi-naive. A consequence that a round can add needs at least one
premise that the previous round added; any other was derived before.

- The first round applies every rule to the whole view.
- A later round reads, for each premise of a rule in turn, only the *added* rows
  for that premise, and joins them with the other one. For the first premise the
  other one reads the current view. For the second it reads the previous view,
  so that a pair of two added rows is not derived twice.
- The `rdfs` profile continues from the fixpoint of its previous run of the rules
  instead of starting again.

The rounds themselves are unchanged: each one derives the same new triples as
before, and needs the same number of rounds.

### Stores decide whether they can tell

`TripleSource::scan_added` opens a scan over the rows that an earlier snapshot
does not have. Its default answer is that the source cannot tell, and the round
then applies the rule to the whole view. Existing stores therefore stay correct
without a change. The added rows stay in storage; the engine never collects them.

### Joins

This is how the library joins over any store. The command applies whole rounds to its
own sorted runs instead ([ADR 0015](0015-sorted-column-runs.md)), with the same result.

The rows that drive a join are read once. Consecutive rows that lead to the same
probe of the other premise share it, up to 256 rows. Up to 64 probes are open at a
time, for at most 4,096 driving rows, so that storage can work ahead. A
consequence equal to one of its own premises is not offered to the store.

The proof of an inference still has its premises in the order of the shared rule
definition, and uses only triples stored in earlier rounds. With several proofs of
one triple, the recorded one can differ from that of earlier versions.

## Evidence

- `tests/semi_naive.rs` compares both ways of evaluation on 300 generated graphs,
  in which schema terms are also subjects and objects, for both rule profiles:
  equal closures and equal numbers of rounds.
- [ADR 0015](0015-sorted-column-runs.md) has measurements of the command.
