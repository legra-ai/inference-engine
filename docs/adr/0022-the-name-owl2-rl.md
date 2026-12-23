---
title: The name owl2-rl
permalink: /architecture/the-name-owl2-rl/
nav_order: 36
grapharch:
  subject: urn:inference-engine:docs:the-name-owl2-rl
---
# ADR 0022: The name `owl2-rl`

Status: Accepted. Implemented.

## Context

[ADR 0017](0017-owl2-rl-beyond-the-relational-core.md) refuses the name `owl2-rl` until every
rule of tables 4 to 9 of the
[OWL 2 RL standard](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules)
is there. Four rules without premises and one datatype were missing: `prp-ap`, `cls-thing`,
`cls-nothing1`, `rdf:PlainLiteral` and `rdfs:Literal` in `dt-type1`, and the members of
`rdf:PlainLiteral`. This decision adds them, and says when a run may have the name.

## Decision

### 1. The facts of the standard belong to `owl-relational`

A closure (`rdfs`) that also has the block `owl-relational` has the facts of `prp-ap`,
`cls-thing`, `cls-nothing1` and `dt-type1` as axioms. They are the start of the `scm-*` rules of
that block: `scm-cls` needs `owl:Thing a owl:Class`. There is no new block name for them,
and runs without `owl-relational` do not change. A block without `rdfs` has rules only, and no
axioms, as before.

Of `dt-type1`, a run states the datatypes that it interprets, and `rdfs:Literal`. With
`--ignore-datatype xsd:date` it does not say that `xsd:date` is a datatype.

What follows from these facts holds in every graph. So the command leaves it out unless
`--include-axioms` is given, as it does with the RDFS axioms. An ontology that states
`owl:Thing a owl:Class` itself has that statement in the output, and no longer has, for
example, `owl:Thing rdfs:subClassOf owl:Thing`.

### 2. `rdf:PlainLiteral` has text with and without a language

Its values are those of `xsd:string` and `rdf:langString`. A literal that is written with this
datatype has the language in its text: `"cat@en"^^rdf:PlainLiteral` is the same value as
`"cat"@en`, and `"cat@"^^rdf:PlainLiteral` is `"cat"`.

`rdf:dirLangString` is not in it. RDF 1.2 added that datatype after
[`rdf:PlainLiteral`](https://www.w3.org/TR/rdf-plain-literal/) was defined, and its values
have a third part, the base direction. `rdf:PlainLiteral` cannot write that part, and without it
two different values would be one.

The datatype is part of OWL 2 RL and not of RDF, so only runs with `owl-relational` interpret
it. All text is in it, which would be one more fact for each text of the input. So, like
every datatype that nothing depends on, it has members only if the input or a rule names it,
or with `--include-axioms`.

### 3. `owl2-rl` is the name of a complete run

`owl2-rl` stands for `rdfs`, `owl-relational`, `owl-equality`, `owl-consistency` and
`owl-lists`. This is the default selection too. The default keeps its five names in the metadata,
because it can get more rules later, and `owl2-rl` cannot.

A run has the name only if literals mean what the standard says. With another
`--numeric-identity` than the default, or if `--ignore-datatype` has one of the 32 datatypes of
`dt-type1`, the run has the same rules, but stderr says that it is not OWL 2 RL and why, and the
metadata names the five blocks. Such arguments are not an error: a person who wants
these rules with other numbers can have them. Ignoring a datatype outside the standard,
such as `xsd:date`, changes nothing about the name.

`owl-horst` stays refused.

### 4. In the library, only a closure is OWL 2 RL

`Reasoner` runs rules, without axioms or datatypes. With `ExecutionProfile::Owl2Rl` it has all
rules, and its `profile()` is `None`. `Rdfs12Closure::with_profile` adds the rest, and
`Rdfs12Closure::profile()` tells whether a closure has all of it. The comparison of values is up
to the store, which the documentation of both says.

### 5. The W3C cases are pinned with their results

The tests run the 68 approved cases with profile RL and the RDF-based semantics, 98 checks.
They have the exact text of the W3C archive, with its hash and licence. Three cases are published only
in the Functional-Style Syntax, so their axioms are in Turtle in a folder of their own.

16 checks ask for an entailment that no rule of the standard concludes. They are in the
test by name with the reason. The test fails if another case fails, and also if one of the 16
starts to pass. [OWL 2 RL](../owl2-rl.md#w3c-test-cases) has the same list for readers.

## Consequences

The command can say `all rules of OWL 2 RL`, and does so for the default as well. This is a
statement about rules. The standard promises complete answers only for some ontologies and
facts, and the documentation says so where it uses the name.
