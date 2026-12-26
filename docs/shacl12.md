---
title: SHACL 1.2 controller
permalink: /shacl12/
parent: Rust library
nav_order: 10
grapharch:
  subject: urn:inference-engine:docs:shacl12
---
# Run a schedule of SHACL rules

Do you just want to run rules in SHACL? Use the [command](cli.md#rules-in-shacl) or
[the complete engine](library.md#run-the-complete-engine). This page is for developers who run SHACL rules
on their own database, with their own query engine.

`shacl12::Controller` decides which rule runs when, as the
[SHACL 1.2 Inference Rules draft of 10 November 2026](https://www.w3.org/TR/2026/WD-shacl12-inference-rules-20261110/)
describes. Your code reads the shapes and runs the queries. So this is one part of a SHACL processor, and
not all of it.

## What the controller does

1. It takes the layers in order, from the lowest `sh:layer` to the highest.
2. In a layer, rules with `sh:runOnce` run first, once.
3. The other rules then run in the order of `sh:order`, again and again, until a round adds nothing new.
4. Rules with the same order do not see each other's facts. Their facts are added together, when all of
   them are done. The rules with the next order do see them.

## Prepare the rules

Make a `Plan` from all your rules before anything runs. For each `Rule` you give the query, prepared in
the form that your database uses, and its `RuleSchedule` from `shacl-structural-model`.

- Refuse rules that you cannot run. Do not skip them silently, and do not run them as the older SHACL-AF.
- Leave out deactivated rules.
- Give each rule only once, also if several shapes have it.
- Without `sh:layer` or `sh:order` the value is 0, and without `sh:runOnce` it is false. Numbers are
  compared exactly.
- Set a maximum number of rules. It is checked before the controller sorts them.

## What your database has to do

Implement `RuleBackend`:

- **Before a layer**, `begin_layer` gives you its rules. Work out the derived triples that they need.
- **Give each group of rules a fixed view of the data.** Facts that you write later must not show up in it.
- **Run a rule** once by itself if it does not belong to a shape. Otherwise run it for each target node of
  its shapes, and check the conditions. A node counts once, also if two shapes have it as a target.
- **After a layer**, `finish_layer` removes triples that were only there as derived triples. If a rule also
  inferred such a triple, it stays.
- **At the end**, `finish` removes temporary triples.
- **Keep new facts on disk** if they can be many. The controller itself only keeps the rules and a few
  counters in memory.
- **Record where a fact came from**: the rule, the target node, the graphs and the round. Do not label it
  with the name of an RDFS rule.

The original data and the shapes must not change during a run.

## Limits and errors

You set limits for the rounds in a layer, the work and the number of new facts. The last round, which adds
nothing, counts too. So do temporary facts. Your database reports work before it does it, and needs limits
of its own for memory, disk and the size of a query.

If anything fails, a limit is reached or the run is cancelled, **nothing of the run is valid**. Throw away
all its facts, also those of finished layers. After a run that succeeded, check that your data has not
changed in the meantime, and then add the new facts in one step. The controller does not do that for you.

## What is tested, and what is missing

`tests/shacl12_w3c.rs` takes one original W3C test, about rules with the same order, and runs its queries
through Oxigraph. That tests the order of rules, and not the rest of SHACL. The adapter in that test is
small and not meant for real use.

There is no ready adapter for a real database, and nothing here reads the rules from a shapes graph for
you. Python and Node.js cannot use this controller.
