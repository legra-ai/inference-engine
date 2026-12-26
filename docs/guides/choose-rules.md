---
title: Choose the rules
description: Which rules inference-engine applies by default, and how to select fewer.
permalink: /guides/choose-rules/
parent: Guides
nav_order: 5
grapharch:
  subject: urn:inference-engine:docs:choose-rules
---
# Choose the rules

If you are not sure, don't choose: without `--rules` the command applies all rules that are
ready. Choose when you want a shorter result.

## The five that matter most

| Rules | What they do | Use them when |
| --- | --- | --- |
| `owl-relational` | Follow relations between classes and between properties: subclasses, inverse, symmetric and transitive properties, and more. | You want the useful facts and little else. |
| `rdfs` | Everything in the RDFS standard, including small facts such as "every class is a subclass of itself". It also checks values such as dates and numbers. | You need what the standard prescribes, or want to [check your data](check-data.md). |
| `owl-equality` | Combine what is known about different names for one thing. | Your sources use [different names](../equal-terms.md). |
| `owl-lists` | Use class definitions with "and", "or" or "one of", such as "a parent is a father or a mother", and chains of relations, such as "the parent of a parent is a grandparent". | Your ontology has such definitions. |
| `owl-consistency` | Report facts that contradict each other, such as a cat that is also a dog. It adds no facts. | You want to [check your data](check-data.md). |

The default is all five. Together they are the W3C standard OWL 2 RL, so `--rules owl2-rl` is
short for them. [OWL 2 RL](../owl2-rl.md) lists its 78 rules. There are also [smaller sets](../cli.md#select-rules).

## Compare them

`pets.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:Dog rdfs:subClassOf ex:Animal .
ex:owns rdfs:domain ex:Person .
ex:owns owl:inverseOf ex:ownedBy .

ex:Fido a ex:Dog .
ex:Anna ex:owns ex:Fido .
```

Only the smallest set, which knows about subclasses:

```sh
inference-engine pets.ttl --rules rdfs-subclass --emit inferred --no-metadata
```

```turtle
ex:Fido a ex:Animal .
```

A larger one:

```sh
inference-engine pets.ttl --rules owl-relational --emit inferred --no-metadata
```

```turtle
ex:Fido a ex:Animal .
ex:Fido ex:ownedBy ex:Anna .
ex:Anna a ex:Person .
```

All of them:

```sh
inference-engine pets.ttl --emit inferred --no-metadata
```

The command ends with the number of facts:

```text
rules=rdfs,owl-relational,owl-equality,owl-consistency,owl-lists; asserted=5; inferred=33; emitted=33; metadata=0
```

The three facts above are among the 33. The others are facts such as "Fido is a resource" and "Dog is a
class".

## Combine them

Separate the names with a comma. The order makes no difference:

```sh
inference-engine pets.ttl --rules owl-relational,owl-equality --no-metadata
```

`--rules` replaces the default, so name every set you want.

## Add your own

Put the name of a file with [SPARQL 1.2 RL rules](../sparql-rl.md) among the others:
`--rules owl2-rl,my-rules.srl`.

They can test and calculate values, count, and make new nodes. [Rules to copy](rule-examples.md) has
examples.

## Not there yet

SHACL shapes [check data](check-data.md), and [rules in SHACL](rule-examples.md#write-the-rule-in-shacl) run together with the rules you choose. [Current capabilities](../alpha-scope.md) has the details.
