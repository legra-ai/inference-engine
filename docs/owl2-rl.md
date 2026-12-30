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
packages](guides/python-and-node.md) too. In Rust it is `ExecutionProfile::Owl2Rl`. See the
[Rust library](library.md).

## What it does and does not do

- **It runs all 78 rules**, on any RDF graph. Each rule has a test.
- **It does not find everything that follows from OWL.** OWL can say more than these rules can work
  out. The W3C chose them because they stay fast, and
  [says when they are enough](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules)
  (theorem PR1). The [W3C test cases](#w3c-test-cases) below show what they miss.
- **It does not check whether your ontology stays within OWL 2 RL.** The rules run on any data. For
  a part of OWL that is not in OWL 2 RL there may be no rule, and then nothing follows from it. The
  command [tells you](cli.md#statements-that-the-rules-do-not-use) which terms it did not use.

### What you will not see in the output

- **Facts that are true in every graph**, such as "`owl:Thing` is a class". Use `--include-axioms`
  to get them.
- **The same facts again for each equal name.** You get them once, with links between the names.
  Use `--same-as expanded` to get them for every name. See [Equal terms](equal-terms.md).
- **"This number is not that number"** (`dt-diff`). A million different numbers would give a
  trillion of these facts. The engine compares the numbers when it looks for contradictions.
- **Facts about a literal**, such as "`5` is an integer". RDF does not allow a literal as the
  subject of a statement. The engine does use these facts.
- **Wrong conclusions**, such as "1 is the same as 2". You get a finding that reports the problem.
  All other facts stay.

### Lists with a problem

A list that is broken, for example because it has no end, is not used. The report calls this a
violation, because some conclusions can be missing. A property chain with more than 32
properties is not used either. That is a warning. Keys have no such limit.

### Options that change the meaning

With two options a run is no longer OWL 2 RL, because values then mean something else:
`--numeric-identity` with a policy other than the default, and `--ignore-datatype` with one of the
32 datatypes of the standard. The command says so, and the metadata lists the five rule sets
instead of `owl2-rl`.

## Plain text: `rdf:PlainLiteral`

One of the 32 datatypes is `rdf:PlainLiteral`. It covers all text, with or without a language,
such as `"cat"` and `"chat"@fr`. It does not cover numbers, or text with a writing direction
(`rdf:dirLangString`, new in RDF 1.2).

The output does not repeat this for every text. You only see it if your data uses the name
`rdf:PlainLiteral`, or with `--include-axioms`.

## All rules

The last column says which [rule set](cli.md#select-rules) has the rule. A rule that says what
cannot be true adds no facts. It finds contradictions.

### Equality (table 4)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `eq-ref` | Everything is the same as itself. | `owl-equality` |
| `eq-sym` | If A is the same as B, then B is the same as A. | `owl-equality` |
| `eq-trans` | If A is the same as B, and B is the same as C, then A is the same as C. | `owl-equality` |
| `eq-rep-s` | Two names for the same thing share all facts in which the thing is the subject. | `owl-equality` |
| `eq-rep-p` | The same, for facts in which it is the property. | `owl-equality` |
| `eq-rep-o` | The same, for facts in which it is the value. | `owl-equality` |
| `eq-diff1` | Two things cannot be both the same and different. | `owl-equality`, `owl-consistency` |
| `eq-diff2` | Things in one `owl:AllDifferent` cannot be the same. | `owl-consistency` |
| `eq-diff3` | The same, for a list that is written with `owl:distinctMembers`. | `owl-consistency` |

### Properties (table 5)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `prp-ap` | The nine built-in annotation properties, such as `rdfs:label`, are annotation properties. | `owl-relational` |
| `prp-dom` | Anything that has a property belongs to the domain of that property. | `rdfs` |
| `prp-rng` | Any value of a property belongs to the range of that property. | `rdfs` |
| `prp-fp` | A functional property has only one value, so two values are the same thing. | `owl-equality` |
| `prp-ifp` | Two things with the same value for an inverse functional property are the same thing. | `owl-equality` |
| `prp-irp` | Nothing can be related to itself by an irreflexive property. | `owl-consistency` |
| `prp-symp` | If A is related to B by a symmetric property, B is related to A. | `owl-relational` |
| `prp-asyp` | If A is related to B by an asymmetric property, B cannot be related to A. | `owl-consistency` |
| `prp-trp` | If a transitive property leads from A to B and from B to C, it leads from A to C. | `owl-relational` |
| `prp-spo1` | A fact with a property is also true with each of its superproperties. | `rdfs` |
| `prp-spo2` | A chain of properties, such as parent and then brother, gives a fact with another one, such as uncle. | `owl-lists` |
| `prp-eqp1` | What is true with a property is true with an equivalent property. | `owl-relational` |
| `prp-eqp2` | The same, in the other direction. | `owl-relational` |
| `prp-pdw` | Two disjoint properties cannot relate the same two things. | `owl-consistency` |
| `prp-adp` | The same, for all properties in an `owl:AllDisjointProperties`. | `owl-consistency` |
| `prp-inv1` | If A is related to B by a property, B is related to A by its inverse. | `owl-relational` |
| `prp-inv2` | The same, from the inverse to the property. | `owl-relational` |
| `prp-key` | Two members of a class with the same key are the same thing. | `owl-equality` |
| `prp-npa1` | A fact cannot be true if a negative assertion denies it. | `owl-consistency` |
| `prp-npa2` | The same, for a fact with a literal as its value. | `owl-consistency` |

### Classes (table 6)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `cls-thing` | `owl:Thing` is a class. | `owl-relational` |
| `cls-nothing1` | `owl:Nothing` is a class. | `owl-relational` |
| `cls-nothing2` | Nothing can belong to `owl:Nothing`. | `owl-consistency` |
| `cls-int1` | Anything that belongs to all classes of an intersection belongs to the intersection. | `owl-lists` |
| `cls-int2` | Anything that belongs to an intersection belongs to all its classes. | `owl-lists` |
| `cls-uni` | Anything that belongs to one class of a union belongs to the union. | `owl-lists` |
| `cls-com` | Nothing can belong to both a class and its complement. | `owl-consistency` |
| `cls-svf1` | Anything with a value from the class of an `owl:someValuesFrom` restriction belongs to the restriction. | `owl-relational` |
| `cls-svf2` | The same, if any value will do (`owl:Thing`). | `owl-relational` |
| `cls-avf` | If something belongs to an `owl:allValuesFrom` restriction, all its values belong to that class. | `owl-relational` |
| `cls-hv1` | Anything that belongs to an `owl:hasValue` restriction has that value. | `owl-relational` |
| `cls-hv2` | Anything with that value belongs to the restriction. | `owl-relational` |
| `cls-maxc1` | Nothing can have a value where at most 0 are allowed. | `owl-consistency` |
| `cls-maxc2` | Where at most 1 value is allowed, two values are the same thing. | `owl-equality` |
| `cls-maxqc1` | Nothing can have a value from a class where at most 0 from that class are allowed. | `owl-consistency` |
| `cls-maxqc2` | The same, for `owl:Thing`. | `owl-consistency` |
| `cls-maxqc3` | Where at most 1 value from a class is allowed, two values from it are the same thing. | `owl-equality` |
| `cls-maxqc4` | The same, for `owl:Thing`. | `owl-equality` |
| `cls-oo` | Everything listed in an `owl:oneOf` belongs to that class. | `owl-lists` |

### Class axioms (table 7)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `cax-sco` | A member of a class also belongs to its superclasses. | `rdfs` |
| `cax-eqc1` | A member of a class also belongs to an equivalent class. | `owl-relational` |
| `cax-eqc2` | The same, in the other direction. | `owl-relational` |
| `cax-dw` | Nothing can belong to two disjoint classes. | `owl-consistency` |
| `cax-adc` | The same, for all classes in an `owl:AllDisjointClasses`. | `owl-consistency` |

### Datatypes (table 8)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `dt-type1` | The 32 datatypes of OWL 2 RL are datatypes. | `owl-relational` |
| `dt-type2` | A literal belongs to each datatype that has its value. | `rdfs` |
| `dt-eq` | Literals with the same value, such as `1` and `01`, are the same. | `owl-equality` |
| `dt-diff` | Literals with different values are different. | `owl-equality` |
| `dt-not-type` | A literal cannot belong to a datatype that does not have its value. | `rdfs` |

### Schema (table 9)

| Rule | What it says | Rule set |
| --- | --- | --- |
| `scm-cls` | Every class is equivalent to itself, and a subclass of itself and of `owl:Thing`. `owl:Nothing` is a subclass of every class. | `owl-relational` |
| `scm-sco` | A subclass of a subclass is also a subclass. | `rdfs` |
| `scm-eqc1` | Equivalent classes are subclasses of each other. | `owl-relational` |
| `scm-eqc2` | Classes that are subclasses of each other are equivalent. | `owl-relational` |
| `scm-op` | Every object property is equivalent to itself, and a subproperty of itself. | `owl-relational` |
| `scm-dp` | The same, for every datatype property. | `owl-relational` |
| `scm-spo` | A subproperty of a subproperty is also a subproperty. | `rdfs` |
| `scm-eqp1` | Equivalent properties are subproperties of each other. | `owl-relational` |
| `scm-eqp2` | Properties that are subproperties of each other are equivalent. | `owl-relational` |
| `scm-dom1` | If a class is a domain of a property, so are its superclasses. | `owl-relational` |
| `scm-dom2` | A subproperty has the domains of its superproperties. | `owl-relational` |
| `scm-rng1` | If a class is a range of a property, so are its superclasses. | `owl-relational` |
| `scm-rng2` | A subproperty has the ranges of its superproperties. | `owl-relational` |
| `scm-hv` | Of two `owl:hasValue` restrictions with the same value, the one on the subproperty is a subclass of the other. | `owl-relational` |
| `scm-svf1` | Of two `owl:someValuesFrom` restrictions on the same property, the one with the subclass is a subclass of the other. | `owl-relational` |
| `scm-svf2` | Of two with the same class, the one on the subproperty is a subclass of the other. | `owl-relational` |
| `scm-avf1` | Of two `owl:allValuesFrom` restrictions on the same property, the one with the subclass is a subclass of the other. | `owl-relational` |
| `scm-avf2` | Of two with the same class, the one on the superproperty is a subclass of the other. | `owl-relational` |
| `scm-int` | An intersection is a subclass of each of its classes. | `owl-lists` |
| `scm-uni` | Each class of a union is a subclass of the union. | `owl-lists` |

The facts of `dt-diff` are [never in the output](#what-you-will-not-see-in-the-output).

## W3C test cases

The W3C published test cases for OWL 2. This project runs those for OWL 2 RL on RDF graphs (profile RL, RDF-Based Semantics).
They come from [`owl2-conformance`](https://github.com/EKGF/owl2-conformance), which has all approved test cases, asks the
questions and judges the answers. Each check is a test of its own. The library answers all of them, and the command some:

| Question | Checks | Right answer | Nothing found, and that is right | Follows, but not found | The check is wrong |
| --- | --- | --- | --- | --- | --- |
| Is there no contradiction? | 54 | 0 | 54 | 0 | 0 |
| Is there a contradiction? | 14 | 14 | 0 | 0 | 0 |
| Does this follow? | 26 | 10 | 0 | 9 | 7 |
| Does this not follow? | 4 | 0 | 4 | 0 | 0 |

"Nothing found" has a column of its own, because a program that does nothing gets the same there. Rules can find a
contradiction, but they cannot prove that there is none. So do not add up the columns.

### What the rules do not find

The test cases ask for everything that follows from OWL, and the 78 rules cannot find all of it. In these nine cases the expected
fact does follow, but no rule leads to it. So no program with only these rules finds it.

| Case | Expected | Why no rule finds it |
| --- | --- | --- |
| `WebOnt-differentFrom-001` | If a is different from b, then b is different from a. | Only `dt-diff` concludes that things are different, and only for literals. |
| `New-Feature-DisjointObjectProperties-001` | A father and a mother are different, if nobody can be both of the same person. | The same. |
| `owl2-rl-rules-fp-differentFrom` | Two things with different values of a functional property are different. | The same. |
| `owl2-rl-rules-ifp-differentFrom` | Two values of different things are different, for an inverse functional property. | The same. |
| `WebOnt-I5.8-006` | A property with the range `xsd:byte` also has the range `xsd:short`. | No rule compares the values of two datatypes. |
| `WebOnt-I5.8-008` | A property with two datatypes as its ranges has a third, which has all values that are in both. | The same. |
| `WebOnt-I5.8-009` | The same, with two ranges that only share the number 0. | The same. |
| `New-Feature-ReflexiveProperty-001` | Everything is related to itself by a reflexive property. | `owl:ReflexiveProperty` is not in OWL 2 RL, and no rule reads it. |
| `chain2trans1` | A property that contains its own chain is transitive. | No rule concludes that a property is transitive. The facts of such a property are all derived. |

The tests know this list. They fail if one of these is found after all, or if anything else is not.

### Checks that are wrong

In seven other cases the W3C says that something follows, and under the RDF-Based Semantics it does not. OWL 2 has two ways to
say what an ontology means. The conclusions of these cases need a class, a restriction or a list that the data does not have. Under
the Direct Semantics that is no problem, because there such a thing is only a way to write something down. Under the RDF-Based
Semantics it must exist, and nothing makes it exist.

The engine does not find these conclusions, and that is right.

| Case | What the W3C expects |
| --- | --- |
| `DisjointClasses-001` | A member of a class is in the complement of a disjoint class. |
| `DisjointClasses-003` | The same, for three disjoint classes. |
| `New-Feature-ObjectQCR-002` | A thing is in the complement of a class, because it would have too many values. |
| `New-Feature-DisjointDataProperties-002` | Some things are all different, in a new `owl:AllDifferent`. |
| `New-Feature-DisjointObjectProperties-002` | The same, for things instead of texts. |
| `WebOnt-I5.26-010` | There is a class of all things that have the property. |
| `WebOnt-I5.5-005` | There is a class that is the union of one class. |

This is the view of `owl2-conformance`, not of the W3C. It has the
[proof](https://github.com/EKGF/owl2-conformance/tree/main/sources/w3c-owl2/evidence).

[ADR 0017](adr/0017-owl2-rl-beyond-the-relational-core.md) and
[ADR 0022](adr/0022-the-name-owl2-rl.md) have the decisions. [Equal terms and values](design/equality.md) and
[Rules about lists and contradictions](design/owl-rules.md) explain how it works.
