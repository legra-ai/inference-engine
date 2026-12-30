---
title: The name owl2-rl
permalink: /architecture/the-name-owl2-rl/
nav_order: 36
grapharch:
  subject: urn:inference-engine:docs:the-name-owl2-rl
---
# ADR 0022: The name `owl2-rl`

## Context

[OWL 2 RL](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules) is defined by the rules in tables 4 to 9 of the
standard. A person who sees the name `owl2-rl` relies on all of them, and on the values that the standard gives to literals. A run with fewer rules or other values must
not have the name.

## Decision

### `owl2-rl` is the name of a complete run

`owl2-rl` stands for the rule sets `rdfs`, `owl-relational`, `owl-equality`, `owl-consistency` and `owl-lists`, which have every rule of tables
4 to 9. This is also what the default runs.

- **The meaning of the name never changes.** The default can get more rules, and `owl2-rl` cannot. So the metadata of a run with the default names the five
  sets.
- **A run has the name only if literals mean what the standard says.** With a policy for equal numbers other than the default, or if one of the 32 datatypes of `dt-type1`
  is ignored, the run has the same rules but not the name. Stderr says so and why, and the metadata names the five sets. This is no
  error: a person can want these rules with other numbers.
- Ignoring a datatype outside the standard, such as `xsd:date`, changes nothing about the name.
- The name is a statement about rules. The documentation says where it uses the name that the standard promises complete answers only for some
  ontologies and facts.
- `owl-horst` is refused.

### The facts of the standard belong to `owl-relational`

A closure (`rdfs`) with the block `owl-relational` has the facts of `prp-ap`, `cls-thing`, `cls-nothing1` and `dt-type1` as axioms. They have no block of
their own. A block without `rdfs` has rules only, and no axioms.

What follows from these facts holds in every graph, so a run leaves it out unless `--include-axioms` is given, as with the axioms of
RDFS. A run states only the datatypes that it interprets, and `rdfs:Literal`.

### `rdf:PlainLiteral` is text with and without a language

Its values are those of `xsd:string` and `rdf:langString`. Only runs with `owl-relational` interpret it, as it is part of OWL 2 RL and not of RDF.
It gets members only if the input or a rule names it, or with `--include-axioms`.

### In the library, only a closure is OWL 2 RL

`Reasoner` runs rules, without axioms or datatypes, so its `profile()` never says OWL 2 RL. `Rdfs12Closure::with_profile` adds the rest, and
`Rdfs12Closure::profile()` tells whether a closure has all of it. The comparison of values is up to the store, and the documentation of both says so.

### The W3C test cases come from a crate, and their results are pinned

The approved cases with profile RL and the RDF-based semantics run with the tests. The development dependency `owl2-conformance` has the exact text of
the W3C and judges the answers. A check that no rule of the standard can pass is listed by name with the reason. The crate names the checks that are wrong
under this semantics. The test fails if another check fails, if a listed or a wrong one starts to pass, and if the number of checks changes.

## Alternatives

- **A name of its own for the facts of the standard.** They are the start of the rules in `owl-relational`, which are not complete without them.
- **An error for `owl2-rl` with other numbers.** Nobody could then have these rules with other numbers.
- **`rdf:dirLangString` in `rdf:PlainLiteral`.** RDF 1.2 added that datatype after
  [`rdf:PlainLiteral`](https://www.w3.org/TR/rdf-plain-literal/) was defined. Its values have a base direction, which `rdf:PlainLiteral` cannot write, and
  without it two different values would be one.

## Consequences

- A run with the default says `all rules of OWL 2 RL` as well.
- The published list of checks that do not pass is always right, as a test compares it.

[Design](../design/owl-rules.md#the-facts-and-datatypes-that-complete-owl-2-rl) explains how it works, and [OWL 2 RL](../owl2-rl.md) lists all
rules and test results.
