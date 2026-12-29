---
title: Rounds of rules
description: How the engine evaluates rule programs in rounds over added facts, and why nothing is missed.
permalink: /design/rounds/
parent: Design
nav_order: 8
grapharch:
  subject: urn:inference-engine:docs:rounds-design
---
# Rounds of rules

[ADR 0011](../adr/0011-incremental-rounds.md) decides that rounds read added facts, and
[ADR 0016](../adr/0016-one-rule-program-form.md) that all rules have one form. This page explains how both work.

## Rounds over added triples

Evaluation is semi-naive. A consequence that a round can add needs at least one premise that the previous round added; any
other was derived before.

- The first round applies every rule to the whole view.
- A later round reads, for each premise of a rule in turn, only the *added* rows for that premise, and joins them with the
  other ones. For the added rows of premise *i*, the premises before it read the earlier view and those after it the current
  one, so a match is found once. With two premises: for the first premise the other one reads the current view. For the
  second it reads the previous view, so that a pair of two added rows is not derived twice.
- The RDFS closure continues from the fixpoint of its previous run of the rules instead of starting again.

The rounds themselves are the same as without this: each one derives the same new triples, and as many rounds are needed.

`TripleSource::scan_added` opens a scan over the rows that an earlier snapshot does not have. Its default answer is that the
source cannot tell, and the round then applies the rule to the whole view.

## Rules without work

The rules of OWL are always there, and most graphs give them nothing to do. Two tests keep the command from reading facts for
them. Both are exact.

- **A premise without a row.** Before a rule is applied for the added rows of one of its premises, the command looks whether
  each premise has a row with its constants among the rows that this premise reads. If one has none, there is no match.
  Nothing is remembered: every round asks again, so the rule applies in the round in which the missing row is among those
  that it reads.
- **A conclusion that is a premise.** With `c ≡ c`, the rule `c ≡ d, x a c → x a d` derives `x a c` from `x a c`. A partial
  match is dropped as soon as its values make the conclusion equal to one of the premises, whatever the open ones are. That
  row is in the graph already.

Neither looks at the kind of a graph, so data can still change the schema. These are the only ways in which a rule is left
out.

## How a program is evaluated

A program is validated and stratified by the shared model, and each literal, term and form of head is matched exhaustively, so
that a kind that the model gets later is refused and not ignored. Constants are resolved in a store once per run. Variables
are numbered, and a match is one row of values.

### Over any store

This is how the library joins over the store of a caller. One push join serves any number of premises. A store of any kind has
no statistics, so the form of the rule decides in which order its premises are read.

The rows that drive a join are read once. Consecutive partial matches that lead to the same probe of the next premise share
it, up to 256 of them. Up to 64 probes are open at a time, and at most 4,096 partial matches wait for each premise, so that
storage can work ahead within a fixed amount of memory. A consequence equal to one of its own premises is not offered to
the store.

An inferred triple is sent with `ReasoningStore::stage`, which need not wait for the outcome. The store ignores a triple that
it already has, and counts the new ones, at the latest when `settle` is called. The default implementations insert one triple
at a time. The number of new triples can thus lag behind the ones that were sent, so a run can notice slightly later that it
exceeded its limit on inferred facts.

### In the store of the command

`ReasoningStore::begin_round` lets a store evaluate a whole round by itself, with the rules that the executor compiled. The
store of the command does so on its [sorted runs](storage.md#rows-are-sorted-runs-of-columns), with the same result.

### Proofs

A proof has the facts of all premises in rule order. With several proofs of one triple, the recorded one depends on the order in
which rows are read. The proof goes to the store with its conclusion.

## How it is verified

- `tests/semi_naive.rs` compares both ways of evaluation on 300 generated graphs, in which schema terms are also subjects and
  objects, for both rule profiles: equal closures and equal numbers of rounds.
- `tests/owl_activation.rs` gives each rule each of its premises late, by inference, and compares the command with a plain
  evaluation, also for graphs in which the vocabulary has every position.
- [Storage of a run](storage.md#measurements) has measurements of the command.
