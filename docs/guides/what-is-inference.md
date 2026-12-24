---
title: What is inference?
description: What it means to infer facts from data, with everyday examples and no logic.
permalink: /guides/what-is-inference/
parent: Guides
nav_order: 2
grapharch:
  subject: urn:inference-engine:docs:what-is-inference
---
# What is inference?

Someone tells you: "Fido is a dog." You also know that every dog is an animal. So you know
that Fido is an animal, although nobody said it. That step is inference.

A computer does not take that step by itself. If your data says that Fido is a dog, and you
search it for animals, Fido is not in the result. inference-engine takes the step for you: it
reads the facts, works out what follows, and writes that down too.

## Facts and rules

It needs two things.

**Facts** are short sentences with three parts, such as "Anna owns Fido". RDF is the
standard way to write such facts, so that data from different sources fits together.

**Rules** say what follows from what. "If every A is a B, and x is an A, then x is a B." You
don't write these rules. They are part of web standards, and are built in.

What you do write are facts about your own words. This one says that every dog is an animal:
`ex:Dog rdfs:subClassOf ex:Animal`.

A collection of such facts is called a schema, a vocabulary or an ontology. There are
ready-made ones for many fields.

## What you can say

`family.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:motherOf rdfs:subPropertyOf ex:parentOf .
ex:parentOf owl:inverseOf ex:childOf .
ex:partOf a owl:TransitiveProperty .
ex:marriedTo a owl:SymmetricProperty .

ex:Rose ex:motherOf ex:Tom .
ex:Rose ex:marriedTo ex:Jack .
ex:Kitchen ex:partOf ex:House .
ex:House ex:partOf ex:Street .
```

```sh
inference-engine family.ttl --rules owl-relational --emit inferred --no-metadata
```

```turtle
ex:Rose ex:parentOf ex:Tom .
ex:Tom ex:childOf ex:Rose .
ex:Jack ex:marriedTo ex:Rose .
ex:Kitchen ex:partOf ex:Street .
```

| You say | Then it knows |
| --- | --- |
| Being someone's mother is one way of being a parent. | Rose is a parent of Tom. |
| "Parent of" and "child of" are two sides of one relation. | Tom is a child of Rose. |
| "Married to" works both ways. | Jack is married to Rose. |
| A part of a part is a part. | The kitchen is part of the street. |

New facts can lead to more new facts. That Tom is a child of Rose follows from a fact that
was itself inferred. The engine continues until nothing new follows. This is called
[forward chaining](forward-and-backward.md).

## What it is good for

- **Simpler searches.** Ask for animals and get the dogs, cats and horses too.
- **Combined sources.** One source says "works for", the other "employs". Say once how they
  relate, and use either.
- **Fewer things to maintain.** Write each fact once, and derive the rest.

## What it is not

Inference does not guess, and it is not a language model. Each new fact follows from yours by
a fixed rule, so the same data always gives the same facts. If one of your facts is wrong, what
follows from it can be wrong too.

It also adds, and never removes. A schema that says "whoever owns something is a person" does not
reject a company that owns something. It concludes that the company is a person.

## Next

[Find a hidden connection](hidden-connection.md) shows what this can do with several sources.
[Get started](../home/get-started.md) runs a first example in five minutes.
[Choose the rules](choose-rules.md) shows what each set of rules can do.
