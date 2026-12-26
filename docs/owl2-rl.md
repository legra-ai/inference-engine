---
title: OWL 2 RL
description: What owl2-rl is, all 78 rules of the standard, and the results of the W3C test cases.
permalink: /owl2-rl/
parent: Guides
nav_order: 7
grapharch:
  subject: urn:inference-engine:docs:owl2-rl
---
# OWL 2 RL

OWL is the W3C's language for saying what the words in your data mean: that every parent is a
person, that `owns` is the opposite of `owned by`, or that nothing is both a cat and a dog.
OWL 2 RL is the part of it that works with rules. The W3C lists them in
[six tables](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules):
78 rules that add facts to your data or find contradictions in it.

inference-engine has all 78.

## Use it

You already do: without `--rules` the command applies all rules of OWL 2 RL, together with
those of RDFS. The name `owl2-rl` stands for the same set:

```sh
inference-engine data.ttl --rules owl2-rl
```

It is short for `--rules rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`. Write
the name when it has to be clear which standard you rely on. The
[metadata](cli.md#metadata-about-the-run) of the run then names it, and stderr has the line
`all rules of OWL 2 RL`. If the default ever gets more rules, `owl2-rl` stays as it is.

The name works for `inference-engine check`, and in the [Python and Node.js
packages](guides/python-and-node.md) too. In Rust it is `ExecutionProfile::Owl2Rl`, see the
[library](library.md).

## What is claimed

- **All 78 rules run**, on any RDF graph. There is a test for each of them, and one that
  fails if a rule is missing.
- **The output is not every fact that follows from OWL.** The rules do not derive all that
  the meaning of OWL implies. The W3C chose them that way so that they stay fast, and says for
  which ontologies and facts they are enough
  ([theorem PR1](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules)).
  The [W3C test cases](#w3c-test-cases) below show what this means.
- **The graph is not checked for the grammar of OWL 2 RL.** The rules run on all data. If an
  ontology uses something outside the profile, there may be no rule for it.

The output leaves some things out, to keep it readable:

- Facts that are true in every graph, such as "`owl:Thing` is a class", are only counted.
  `--include-axioms` writes them.
- Equal terms have their facts once, with links between the names. `--same-as expanded` writes
  every fact for every name. See [Equal terms](equal-terms.md).
- "This number is not that number" (`dt-diff`) is never written: a million different numbers
  would give a trillion such facts. The engine compares the values instead when it looks for
  contradictions.
- RDF does not allow a literal as the subject of a statement, so a fact such as "`5` is an
  integer" is used but not written.
- If a rule would make a wrong statement, such as "1 is the same as 2" or "`5` is a text", this
  is reported as a finding and the statement is not written. Other facts stay.
- A list that is not well formed, for example without an end, is not used. This is a violation in
  the report, because the data breaks the syntax of OWL and conclusions can be missing.
- A property chain or key with more than 32 properties is not used either. This is a warning.

Two options change what values mean, and a run with them is not OWL 2 RL:
`--numeric-identity` with another policy than the default, and `--ignore-datatype` with one of
the 32 datatypes of the standard. The command then says so, and the metadata has the names of
the five rule sets and not `owl2-rl`.

## Plain text: `rdf:PlainLiteral`

One of the 32 datatypes is `rdf:PlainLiteral`: all text, with or without a language, so
`"cat"` and `"chat"@fr`. A number is not in it. Text with a base direction (`rdf:dirLangString`,
new in RDF 1.2) is not in it either. Such a value has three parts, the text, the language and
the direction, and `rdf:PlainLiteral` was defined with two.

All text is in this datatype, so saying it about each text would only make the output longer.
The command says it if your data uses the name `rdf:PlainLiteral`, or with `--include-axioms`.

## All rules

The last column has the [rule set](cli.md#select-rules) with the rule. The rules that only
find contradictions add no facts.

### Equality (table 4)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `eq-ref` | Every term is the same as itself. | `owl-equality` |
| `eq-sym` | If one term is the same as another, the other is the same as the one. | `owl-equality` |
| `eq-trans` | What is the same as the same term is the same. | `owl-equality` |
| `eq-rep-s` | Equal terms have the same facts, as the subject. | `owl-equality` |
| `eq-rep-p` | Equal terms have the same facts, as the property. | `owl-equality` |
| `eq-rep-o` | Equal terms have the same facts, as the value. | `owl-equality` |
| `eq-diff1` | Two terms cannot be the same and different. | `owl-equality`, `owl-consistency` |
| `eq-diff2` | The members of an `owl:AllDifferent` cannot be the same. | `owl-consistency` |
| `eq-diff3` | The same, for a list that is written with `owl:distinctMembers`. | `owl-consistency` |

### Properties (table 5)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `prp-ap` | The nine built-in annotation properties, such as `rdfs:label`, are annotation properties. | `owl-relational` |
| `prp-dom` | What has a property is in the domain of it. | `rdfs` |
| `prp-rng` | The value of a property is in the range of it. | `rdfs` |
| `prp-fp` | Two values of a functional property are the same. | `owl-equality` |
| `prp-ifp` | Two things with one value of an inverse functional property are the same. | `owl-equality` |
| `prp-irp` | Nothing is related to itself by an irreflexive property. | `owl-consistency` |
| `prp-symp` | A symmetric property holds in both directions. | `owl-relational` |
| `prp-asyp` | An asymmetric property does not hold in both directions. | `owl-consistency` |
| `prp-trp` | A transitive property goes on along a path. | `owl-relational` |
| `prp-spo1` | A fact with a property holds with each property above it. | `rdfs` |
| `prp-spo2` | A chain of properties gives a fact with the property that it defines. | `owl-lists` |
| `prp-eqp1` | Equivalent properties have the same facts, from the first to the second. | `owl-relational` |
| `prp-eqp2` | The same, from the second to the first. | `owl-relational` |
| `prp-pdw` | Two disjoint properties do not relate the same pair. | `owl-consistency` |
| `prp-adp` | Nor do two members of an `owl:AllDisjointProperties`. | `owl-consistency` |
| `prp-inv1` | An inverse property has each fact the other way round. | `owl-relational` |
| `prp-inv2` | The same, from the inverse to the property. | `owl-relational` |
| `prp-key` | Two members of a class with the same key are the same. | `owl-equality` |
| `prp-npa1` | A negative assertion about a thing denies a fact. | `owl-consistency` |
| `prp-npa2` | A negative assertion about a literal denies a fact. | `owl-consistency` |

### Classes (table 6)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `cls-thing` | `owl:Thing` is a class. | `owl-relational` |
| `cls-nothing1` | `owl:Nothing` is a class. | `owl-relational` |
| `cls-nothing2` | Nothing is in `owl:Nothing`. | `owl-consistency` |
| `cls-int1` | What is in every part of an intersection is in the intersection. | `owl-lists` |
| `cls-int2` | What is in an intersection is in every part of it. | `owl-lists` |
| `cls-uni` | What is in a part of a union is in the union. | `owl-lists` |
| `cls-com` | Nothing is in a class and in its complement. | `owl-consistency` |
| `cls-svf1` | What has some value from a class is in the restriction that asks for this. | `owl-relational` |
| `cls-svf2` | The same, for any value (`owl:Thing`). | `owl-relational` |
| `cls-avf` | If all values are from a class, each value is in that class. | `owl-relational` |
| `cls-hv1` | A member of a restriction to one value has that value. | `owl-relational` |
| `cls-hv2` | What has the value is in that restriction. | `owl-relational` |
| `cls-maxc1` | Nothing has a value where at most 0 are allowed. | `owl-consistency` |
| `cls-maxc2` | Two values are the same where at most 1 is allowed. | `owl-equality` |
| `cls-maxqc1` | Nothing has a value from a class where at most 0 are allowed. | `owl-consistency` |
| `cls-maxqc2` | The same, for `owl:Thing`. | `owl-consistency` |
| `cls-maxqc3` | Two values from a class are the same where at most 1 is allowed. | `owl-equality` |
| `cls-maxqc4` | The same, for `owl:Thing`. | `owl-equality` |
| `cls-oo` | Each term in an `owl:oneOf` is in that class. | `owl-lists` |

### Class axioms (table 7)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `cax-sco` | A member of a class is in each class above it. | `rdfs` |
| `cax-eqc1` | Equivalent classes have the same members, from the first to the second. | `owl-relational` |
| `cax-eqc2` | The same, from the second to the first. | `owl-relational` |
| `cax-dw` | Nothing is in two disjoint classes. | `owl-consistency` |
| `cax-adc` | Nor in two members of an `owl:AllDisjointClasses`. | `owl-consistency` |

### Datatypes (table 8)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `dt-type1` | The 32 datatypes of OWL 2 RL are datatypes. | `owl-relational` |
| `dt-type2` | A literal is in each datatype that has its value. | `rdfs` |
| `dt-eq` | Literals with the same value, such as `1` and `01`, are the same. | `owl-equality` |
| `dt-diff` | Literals with different values are different. | `owl-equality` |
| `dt-not-type` | A literal is not in a datatype that does not have its value. | `rdfs` |

### Schema (table 9)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `scm-cls` | Every class is below itself, equivalent to itself, below `owl:Thing` and above `owl:Nothing`. | `owl-relational` |
| `scm-sco` | A class is below all that is above the classes above it. | `rdfs` |
| `scm-eqc1` | Equivalent classes are below each other. | `owl-relational` |
| `scm-eqc2` | Classes below each other are equivalent. | `owl-relational` |
| `scm-op` | Every object property is below and equivalent to itself. | `owl-relational` |
| `scm-dp` | Every datatype property is below and equivalent to itself. | `owl-relational` |
| `scm-spo` | A property is below all that is above the properties above it. | `rdfs` |
| `scm-eqp1` | Equivalent properties are below each other. | `owl-relational` |
| `scm-eqp2` | Properties below each other are equivalent. | `owl-relational` |
| `scm-dom1` | A domain is also each class above it. | `owl-relational` |
| `scm-dom2` | A property has the domains of the properties above it. | `owl-relational` |
| `scm-rng1` | A range is also each class above it. | `owl-relational` |
| `scm-rng2` | A property has the ranges of the properties above it. | `owl-relational` |
| `scm-hv` | Restrictions to one value follow the order of their properties. | `owl-relational` |
| `scm-svf1` | Restrictions to some value follow the order of their classes. | `owl-relational` |
| `scm-svf2` | They follow the order of their properties too. | `owl-relational` |
| `scm-avf1` | Restrictions to all values follow the order of their classes. | `owl-relational` |
| `scm-avf2` | They follow the reverse order of their properties. | `owl-relational` |
| `scm-int` | An intersection is below each part of it. | `owl-lists` |
| `scm-uni` | Each part of a union is below the union. | `owl-lists` |

`dt-diff` is used to find contradictions and never written, as
[explained above](#what-is-claimed).

## W3C test cases

The W3C published test cases for OWL 2. Of the approved ones, 68 are for OWL 2 RL on RDF graphs
(profile RL, RDF-based semantics). They have 98 checks, and all of them run in the tests of
this project:

| Check | Pass | Do not pass |
| --- | --- | --- |
| There is no contradiction | 54 | 0 |
| There is a contradiction | 14 | 0 |
| A graph follows | 10 | 16 |
| A graph does not follow | 4 | 0 |
| All | 82 | 16 |

The cases ask what follows from the meaning of OWL, which is more than the 78 rules derive.
The 16 are such cases: none of the rules has the expected fact as its conclusion, so a program
that applies exactly these rules does not derive it.

| Case | Expected | Why no rule derives it |
| --- | --- | --- |
| `WebOnt-differentFrom-001` | If a is different from b, then b is different from a. | Only `dt-diff` concludes that things are different, and only for literals. |
| `New-Feature-DisjointObjectProperties-001` | A father and a mother are different, if nobody can be both of the same person. | The same. |
| `owl2-rl-rules-fp-differentFrom` | Two things with different values of a functional property are different. | The same. |
| `owl2-rl-rules-ifp-differentFrom` | Two values of different things are different, for an inverse functional property. | The same. |
| `New-Feature-DisjointDataProperties-002` | Some things are all different, in a new `owl:AllDifferent`. | No rule makes a list. |
| `New-Feature-DisjointObjectProperties-002` | Some things are all different, in a new `owl:AllDifferent`. | No rule makes a list. |
| `DisjointClasses-001` | A member of a class is in the complement of a disjoint class. | No rule concludes that a class is a complement. |
| `DisjointClasses-003` | The same, for three disjoint classes. | The same. |
| `New-Feature-ObjectQCR-002` | A thing is in the complement of a class, because it would have too many values. | The same. |
| `WebOnt-I5.26-010` | There is a class of all things that have the property. | No rule makes a class that is not in the data. |
| `WebOnt-I5.5-005` | There is a class that is the union of one class. | The same. |
| `WebOnt-I5.8-006` | A property with the range `xsd:byte` also has the range `xsd:short`. | No rule compares the values of two datatypes. |
| `WebOnt-I5.8-008` | A property with two datatypes as its ranges has a third, which has all values that are in both. | The same. |
| `WebOnt-I5.8-009` | The same, with two ranges that only share the number 0. | The same. |
| `New-Feature-ReflexiveProperty-001` | Everything is related to itself by a reflexive property. | `owl:ReflexiveProperty` is not in OWL 2 RL, and no rule reads it. |
| `chain2trans1` | A property that contains its own chain is transitive. | No rule concludes that a property is transitive. The facts of such a property are all derived. |

A test has this list and fails if one of the cases starts to pass, so that this page stays
true. Three cases are only published in another syntax than RDF. The tests have the same axioms
in Turtle for them. The files come from the
[W3C archive](https://www.w3.org/2009/11/owl-test/approved/all.rdf), copyright © 2009 World Wide
Web Consortium, under the
[W3C Document License](https://www.w3.org/copyright/document-license-2023/).

[ADR 0017](adr/0017-owl2-rl-beyond-the-relational-core.md) and
[ADR 0022](adr/0022-the-name-owl2-rl.md) have the design.
