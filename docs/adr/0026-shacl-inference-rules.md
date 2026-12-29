---
title: SHACL Inference Rules
permalink: /architecture/shacl-inference-rules/
nav_order: 40
grapharch:
  subject: urn:inference-engine:docs:shacl-inference-rules-design
---
# ADR 0026: SHACL Inference Rules

## Context

[SHACL 1.2 Inference Rules](https://www.w3.org/TR/shacl12-inference-rules/), a W3C draft, has rules that infer facts. A rule belongs to a
shape, and then runs for each of the shape's target nodes, or stands alone. It is a SPARQL `CONSTRUCT` query, or three expressions that
give the subject, predicate and object of new facts.

The engine runs rules in [SPARQL 1.2 RL](0023-running-sparql-rl-rules.md) and [checks shapes](0025-shacl-validation.md), and the draft
describes how to translate SHACL rules to SPARQL RL. SPARQL RL puts rules in an order in which a `NOT` reads
only complete facts, and has no result without such an order. SHACL runs the rules again and again in the order that their author gives,
and keeps what a rule once inferred, even if its `NOT` is false in the end. The W3C tests require this.

## Decision

**SHACL rules are translated to the rule program of the engine.** There is no second evaluator for rules.

### Which rules run

| Command | Rules | What shapes see |
| --- | --- | --- |
| A normal run | All that are not deactivated. If `sh:entailment` names rule sets, only those. | As in ADR 0025: what is stated |
| `check` | Those that `sh:entailment` asks for, by `sh:RulesEntailment` or a rule set. Without it none. | With `sh:entailment`, the facts of these rules too |

- **Rules among the inputs are used, as shapes are.** The summary says how many. With `--shapes`, only the rules in those files count, and rules
  among the inputs are data.
- **Named rules run in each layer together with the rules of that layer.** A conclusion of either is a premise of the other.
- **SHACL rules and a SPARQL RL file in one run are refused**, as nothing defines which layers come first.

### What a run infers

- **The result is that of the draft.** A layer takes the fast path, one fixpoint that reads only what is new, only if the order of its
  rules cannot matter. Otherwise it runs step by step, as the draft says.
- **A conclusion of a SHACL rule stays**, even if its `NOT` becomes false.
- **A rule makes a new blank node once** for each target node and each solution of its query, however often it runs. In the draft, each
  execution makes another one, and the rule never ends without `sh:runOnce`.
- **Only the limits of a run end a rule that never ends.** If rules can give themselves or each other new terms again and again, a run
  without a limit on its rounds must warn before they run, and the report must have a note about them. The engine never refuses such rules,
  as some of them have an end. Rules that it cannot look into get no warning, so the absence of one promises nothing.
- **`sh:ruleProcessor "SRL"` asks for the order of SPARQL RL**, with its checks and errors.
- **An expression that fails for a node ends the run** with an error that names the function and the node.
- **A query that cannot be a rule goes to the evaluator of queries in shapes.** Only the time differs.

### Facts that are no result

Values for `sh:expectedPredicate` are gone after their layer, and triples with `sh:tempTriple true` are gone after the last one. The draft
says nothing about named rules, so these are decisions of this engine:

- A conclusion of a named rule stays only if it follows from facts that stay.
- A contradiction about a fact that goes is not reported.
- If two terms are equal only because of a fact that goes, the run ends with an error.
- Only a SHACL rule makes a triple temporary, and only one that a SHACL rule concluded. A statement of the input always stays.
- With a temporary triple goes all that rules concluded about its reifier.

### All of the rules or none

Rules are read, translated and checked as a whole, before an output is opened. Something that the engine does not support, such as an
unknown `sh:ruleProcessor`, refuses all of them, and the message names the rule and the part.

| Rules from | `check` | A normal run |
| --- | --- | --- |
| `--shapes` | Status 2 | Status 2 |
| The inputs | Status 2 if `sh:entailment` asks for them | Goes on without the SHACL rules, with a warning in the report |

**A rule whose condition names a shape that nobody describes is refused**, and so is one whose condition is `[]`. By the letter of SHACL every
node conforms to such a shape, so the rule would infer facts about all its target nodes. [ADR 0029](0029-one-profile-switch.md) has the profile
that follows the letter.

### One scheduler

The engine schedules SHACL rules itself, as the fast path and the steps need its store and joins in one place. `shacl12::Controller`, which
runs the steps of the draft over a store that a program brings, is no part of this architecture.

## Alternatives

- **Require an option or `sh:entailment` in a normal run too.** It is safer for data from strangers, but a file with rules that silently
  do nothing is a surprise, and `--shapes` is there for data that is not trusted.
- **Refuse what SPARQL RL refuses.** Each result would have one clear meaning, but it would not be SHACL, and would fail approved W3C
  tests.
- **Always run literally, as the draft says.** A transitive rule over a million facts would read all of them in each round.
- **A SPARQL query engine for all rules.** It would run all of SPARQL at once, but beside the engine: without spilling to disk or equality,
  and with joins of its own.

## Consequences

- Two rules can each infer something because the other has not done so, and the result has both facts.
- One rule with a condition, an aggregate or a query for the evaluator makes its whole layer run in steps, which can be much slower.

[Design](../design/shacl-rules.md) explains how it works.
