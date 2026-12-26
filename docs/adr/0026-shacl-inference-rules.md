---
title: SHACL Inference Rules
permalink: /architecture/shacl-inference-rules/
nav_order: 40
grapharch:
  subject: urn:inference-engine:docs:shacl-inference-rules-design
---
# ADR 0026: SHACL Inference Rules

Status: Accepted. [Slices 1 to 3](#slices) are implemented.

## Context

SHACL 1.2 has rules that infer facts, in a document of its own:
[SHACL 1.2 Inference Rules, draft of 18 December 2026](https://www.w3.org/TR/shacl12-inference-rules/).
A rule belongs to a shape, and then runs for each of the shape's target nodes, or stands alone. It is
a SPARQL `CONSTRUCT` query, or three expressions that give the subject, predicate and object of new
facts.

The engine already runs rules in [SPARQL 1.2 RL](0023-running-sparql-rl-rules.md) and
[checks shapes](0025-shacl-validation.md). The draft describes, in its appendix, how to translate
SHACL rules to SPARQL RL. So most of this is a translation in front of what exists, and not a new
evaluator.

There is one real difference. SPARQL RL puts rules in an order in which a `NOT` reads only complete
facts, and has no result if there is no such order. SHACL has no such demand. It runs the
rules again and again, in the order that their author gives, and keeps what a rule once inferred,
even if its `NOT` is false in the end. Two rules can each infer something because the other has not
done so yet, and SHACL then has both facts. The W3C tests require this.

## Decision

### On the command line

```sh
inference-engine data.ttl rules.ttl
```

**SHACL rules among the inputs are used**, as shapes are. The summary says how many. `--shapes FILE`
reads rules too, for data that is not trusted, and rules among the inputs are then only data. In the
library, `Engine::shapes` does the same.

| Command | Which rules run | What is validated |
| --- | --- | --- |
| A normal run | All that are not deactivated. If `sh:entailment` names rule sets, only those. | As in ADR 0025: what is stated |
| `check` | Those that `sh:entailment` asks for, by `sh:RulesEntailment` or a rule set. Without it none. | With `sh:entailment`, the facts of the rules too, as the standard requires |

`check` follows the standard: a validator runs rules only if the shapes graph says so. A normal run is
there to infer, so it needs no such statement.

### Together with named rules

`--rules rdfs` or the default run in each layer together with the rules of that layer, as they do
with a SPARQL RL file. A conclusion of either is a premise of the other. For SHACL rules alone,
`--rules none` is new. SHACL rules and a SPARQL RL file in one run are refused, as nothing defines which
layers come first.

### Two ways to run a layer

The draft says that all rules of a layer run again until nothing is new, group by group in the order of
`sh:order`. Doing that literally reads every fact in every round.

1. **If the order cannot matter, the engine takes its fast path.** That holds for a layer whose
   rules have no aggregate, no condition and no `sh:runOnce`, and have a `NOT` only about the
   stated facts. A term that a rule calculates, as with `BIND`, is always the same one, and so is a
   [new blank node](#new-blank-nodes). Any order then has the same result, and the layer is one fixpoint that reads only what is
   new in each round.
2. **Otherwise it does what the draft says**, step by step: the rules that run once, then groups by
   `sh:order`. All rules of a group read the same facts, and what they infer is there for the next
   group. The named rules that run beside them, such as `rdfs`, are at their fixpoint before each step.
   Rules without the parts above still read only what is new.

The second way has a result where SPARQL RL has none. A conclusion stays if its `NOT` becomes false
later, also if a named rule made it false. A rule that counts its own results never ends, and the
limits of the run end it.

### New blank nodes

A rule makes a new blank node once for each target node and each solution of its query, however often it
runs. In the draft, each execution makes another one, so a rule with a blank node in its template runs
forever unless it has `sh:runOnce`. Where the draft has an end, the result is the same, but for one case:
a solution that is found in two rounds and is ruled out after that has two nodes in the draft, and one
here. The rule belongs to the identity of the node, and the way to the target does not: two shapes
that lead to the same target node give one new node.

A rule set with `sh:ruleProcessor "SRL"` asks for the order of SPARQL RL. It runs as such a file does,
with the same checks and errors.

### Targets, conditions and expressions

- **Targets** become patterns in front of the rule, so they are joined and not looped over. They are
  read again for new facts, as the draft requires: a node that a rule makes an instance of a class
  is then a target. Instances of subclasses count, also of subclasses that a rule infers. A rule that
  makes blank nodes makes them once for each target, however many ways lead to it.
- **Conditions** (`sh:condition`) use the passes of the validation. Before each step they check the
  targets of its rules against the shapes. A row for each value says which node it came from, and with
  these rows a failure goes from a nested shape back to the target. The nodes that conform are the rows of a
  relation, which the rule joins with. New facts can take nodes out of it as well, so it is made again each
  time, and a layer with a condition always runs in steps. As in a report, results of `sh:Info` and lower do
  not count. A rule set with `sh:ruleProcessor` cannot have conditions: the order that it finds is about the
  patterns of the queries only.
- **Triple rules** become patterns, one rule for each way in which their expressions give a triple. An
  expression gives a list, and what counts here is which nodes are in it. `shnex:count` counts the list,
  so it is only for expressions that give each node once. An expression whose failure depends on the
  data is refused, such as a function of SPARQL with a path as argument: a rule has no way to fail for
  one node. One that always fails is refused before the run.
- **Rule templates** are filled in before anything else and are then SPARQL rules.
- **`GRAPH <urn:graph:base>`** is `GROUND` of SPARQL RL. The targets are still those of the whole
  graph.
- **Temporary triples and expected derived triples** take part in the run, and are left out of what
  it writes.

### All of the rules or none

Rules are read, translated and checked as a whole, before an output is opened. A part that the engine
does not support, or an unknown `sh:ruleProcessor` or rule type, is a refusal that names the rule and
the part.

| Rules from | `check` | A normal run |
| --- | --- | --- |
| `--shapes` | Status 2 | Status 2 |
| The inputs | Status 2 if `sh:entailment` asks for them | Goes on without the SHACL rules, with a warning in the report |

This is what ADR 0025 has for shapes.

### Slices

The W3C has 49 tests for this. With slices 1 to 3, and slice 2 of [ADR 0025](0025-shacl-validation.md), 43 of them pass.
The file `later.txt` beside those tests has the slice and the missing part for each of the others.

| Slice | What it adds |
| --- | --- |
| 1 | SPARQL rules that can be translated, alone or with targets; prefixes, templates, layers, deactivated rules and shapes, rule sets, `sh:entailment`, `sh:ruleProcessor "SRL"` |
| 2 | The second way to run a layer: `sh:order`, `sh:runOnce`, `NOT`, aggregates and new terms |
| 3 | Triple rules, and `sh:condition` with the constraints that the validation has |
| 4 | Expected derived triples and temporary triples |
| 5 | The other node expressions, and the rest of SPARQL, such as `OPTIONAL`, `UNION`, `*` in paths and `ORDER BY`, with the evaluator of ADR 0025, slice 4 |

After slices 1 and 2 most published rules run. The documentation does not claim conformance before
slice 5 is done, and says which parts are missing until then.

### The scheduler that the library has

`shacl12::Controller` runs the steps of the draft over a store that a program brings. The engine does
not use it: its store and joins need the two ways above in one place. It stays until slice 2 is
released, and is then removed.

## Alternatives

- **Require `--shacl-rules` or `sh:entailment` in a normal run too.** It is safer for data from
  strangers, but a file with rules that silently do nothing is a surprise, and `--shapes` already
  exists for data that is not trusted.
- **Refuse what SPARQL RL refuses.** This is simple and each result would have one clear meaning. It
  would not be SHACL, and would fail approved W3C tests.
- **Always run literally, as the draft says.** One way instead of two. A transitive rule over a
  million facts would read all of them in each round.
- **A SPARQL query engine for the rules.** It would run all of SPARQL at once, but beside the
  engine: with no spilling to disk, equality or proofs, and with joins of its own.
