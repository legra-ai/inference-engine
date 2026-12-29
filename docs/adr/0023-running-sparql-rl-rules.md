---
title: Running SPARQL 1.2 RL rules
permalink: /architecture/running-sparql-rl-rules/
nav_order: 37
grapharch:
  subject: urn:inference-engine:docs:running-sparql-rl-rules
---
# ADR 0023: Running SPARQL 1.2 RL rules

## Context

[ADR 0018](0018-sparql-rl-front-end.md) reads rule files, orders their rules into layers and translates them to Datalog. The engine runs the result
alone, and together with named rule sets such as `rdfs` and `owl2-rl`.

In a rule file, a `NOT` reads only complete facts, because the layers put it after everything that it asks for. Named rules
break this order: `rdfs9` can conclude any `rdf:type`, also after a `NOT` found it to be absent.

## Decision

### A file runs completely or not at all

All rule files are read, checked and translated before the run opens an output. The first part that the engine cannot run ends the command, with the file, the
place and the rule. Nothing is skipped.

Several files are one rule set and are layered together. A blank node label of a `DATA` block belongs to its own file.

### Named rules share the fixpoint

Named rules run in every layer together with the rules of that layer, so a conclusion of either is a premise of the other. With `owl-equality`, equal terms and
[equal values](0021-equal-literal-values.md) are one term for the rules of a file too, also if a rule calculates the value.

What holds in every graph is computed with the named rules only, and stays hidden without `--include-axioms`, also if a rule of a file concludes it. A
rule that states an ill-typed literal is refused in a run with `rdfs`, as the mistake is in the rule and not in each graph.

### Every `NOT` and `GROUP` is true in the result

Together with named rules, the run checks at the end of each graph whether a later fact made a `NOT` or `GROUP` wrong that a rule used. If so:

- The graph is derived again with the named rules alone. All rules of the files are left out, as others can have used the conclusion.
- The finding names the rule, its line and the facts.
- Other graphs keep the conclusions of the rule files.
- The command ends with status 1. A `--strict` run stops with an error.

No inferred fact of such a run is written before its graph is finished.

### Rule files alone always end

Only rules that run once make new terms or calculate values, and no such rule can depend on its own conclusion. Named rules can lead a conclusion back
to one. The limits of the run then end it.

### Results do not depend on the run

- A new blank node belongs to its rule, the place in it, the graph and the values that matched. Each worker and each run gives it the same label. Only UUIDs differ between
  runs.
- `SUM` is exact and rounds once, and `MIN` and `MAX` choose between all terms in a fixed order.
- A match with an error in a calculation is left out, and so is a group with an error in an aggregate.

### Graphs, data blocks and the input

Rules run in each graph by itself. The facts of `DATA` blocks hold in every graph that is reasoned over. They count as inferred, and `GROUND`, which reads the
input alone, does not see them.

### One store for all relations

Triple terms, groups and the relations of the translation are sorted rows like those of the graph, so there is one way to join and spill.
None of them appears in a proof or counts as inferred. The executor of the library refuses what a store of a caller cannot answer, with a typed error.

### Rule files are the plan of a run

The metadata describes each rule file as it does an input. The file is a `prov:hadPlan` of the run, beside the named sets, and is not `prov:used`. A proof
names the rule by its position in the program. [ADR 0029](0029-one-profile-switch.md) decides how a command selects files and named sets.

## Alternatives

- **An order that makes every `NOT` right with named rules.** There is none, as these can conclude almost anything at any time.
- **Refusing each `NOT` in a run with `rdfs`.** This would refuse useful rules.
- **Leaving out only the rule whose `NOT` was wrong.** Others can have used its conclusion.

## Consequences

- Whoever combines `NOT` or `GROUP` with named rules can get a graph without the conclusions of the rule files, depending on the data.
- A run without rule files does none of this.

[Design](../design/sparql-rl.md#the-program-and-its-layers) explains how it works.
