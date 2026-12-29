---
title: SPARQL 1.2 RL front end
permalink: /architecture/sparql-rl-front-end/
nav_order: 32
grapharch:
  subject: urn:inference-engine:docs:sparql-rl-front-end
---
# ADR 0018: SPARQL 1.2 RL front end

[ADR 0023](0023-running-sparql-rl-rules.md) decides how the rules run. This decision is about reading them.

## Context

[SPARQL 1.2 RL](https://www.w3.org/TR/2026/WD-sparql12-rl-20261214/) is the rule language of the W3C. It is a working draft with a test suite, so it can change, and it leaves some points open.
Rule files come as text, can come from anyone, and need messages that help to correct them. All rules of the engine have one form, a program of
`datalog-structural-model` ([ADR 0016](0016-one-rule-program-form.md)).

## Decision

### The draft is pinned

The code follows one Working Draft, that of 14 December 2026, and the grammar and tests of revision `4b7656a19d161089b94f31fe66eaf0519ac6ba9b` of
the W3C repository `data-shapes`. The suite is stored with the tests, unchanged, with a hash of each file. A newer draft is a change of its own that replaces both.

**Where the draft is not clear, each point has one reading.** The [list of these points](../design/sparql-rl.md#where-the-draft-is-not-clear) is public, and
a reading holds until a later draft decides the point. An example: rules accept a literal as a subject, as the grammar does, but no fact matches or
follows, as RDF does not allow it.

### SPARQL syntax and rules are separate

`src/sparql_syntax` owns what the language shares with SPARQL 1.2, such as terms, patterns, expressions and aggregates. It depends on nothing about rules,
so it can become a crate. `src/sparql_rl` owns the rest: rules, data blocks, the checks, the layers and the translation.

Both syntax trees are private. Only the parser makes one, so everything after it can rely on the limits. `sparql_rl` exports only the types of
the syntax that its errors and options contain.

### Text from anyone is safe to read

The parser is written by hand. It limits the size of the text, the nesting, and the size of the terms after shorthand is written out, as a short text can
stand for a very large one. The checks limit the comparisons between rules. Each limit that is exceeded is a typed error.

### The checks follow the definitions of the specification

Well-formedness, the dependencies between rules and the layers are those of the specification. Each rule gets the lowest layer that it can have. If there is no order, the
error names the rules of one circle. `IMPORTS` is read and then refused, as the specification requires of a processor without support for it.

### The translation is complete or an error

The translation keeps the order of the layers, and in each layer separates the rules that run once from those that run until they find nothing new. What the Datalog model
cannot say is an error that names the rule and the place. Nothing is left out silently.

## Alternatives

- **A dependency that reads the language.** None of the crates that the engine depends on reads it, or the parts of SPARQL 1.2 in it.

## Consequences

- Users get messages about mistakes in a rule file before anything runs.
- Some rules that the specification allows are refused, because a `NOT` becomes a rule of its own and the translation then has no order.
- The parser is code to maintain when the draft changes.

[Design](../design/sparql-rl.md) explains how it works.
