---
title: Get started
description: Install inference-engine and infer your first facts in five minutes.
permalink: /get-started/
nav_order: 2
grapharch:
  subject: urn:inference-engine:docs:get-started
---
# Get started

In five minutes you install the command, give it a small file and read what it adds.

## 1. Install it

With [uv](https://docs.astral.sh/uv/getting-started/installation/):

```bash
uv tool install inference-engine
```

With Homebrew, on a Mac with Apple silicon or on Linux:

```bash
brew install legra-ai/tap/inference-engine
```

There are [more ways to install it](../install.md): pip, npm, Cargo or a plain download.
Check that it works:

```bash
inference-engine --version
```

## 2. Write down some facts

Save this text as `pets.ttl`:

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

This is [Turtle](https://www.w3.org/TR/rdf12-turtle/), a text format for RDF. Each line
that ends in a dot is one fact, also called a statement or a triple:

- The first three facts are about words. Every dog is an animal. Whoever owns something is
  a person. "Owns" and "owned by" are the same relation, seen from the two sides.
- The last two are about Fido and Anna.

## 3. Ask what follows

```sh
inference-engine pets.ttl --rules owl-relational --emit inferred --no-metadata
```

You get three new facts. The command writes each name in full, as
`<https://example.org/Fido>`; here they are in short form:

```turtle
ex:Fido a ex:Animal .
ex:Fido ex:ownedBy ex:Anna .
ex:Anna a ex:Person .
```

The options keep this first result short:

| Option | Meaning |
| --- | --- |
| `--rules owl-relational` | Use one set of rules, for relations between classes and properties. |
| `--emit inferred` | Show only the new facts, not the ones you wrote. |
| `--no-metadata` | Leave out the description of the run. |

## 4. Run it on your own data

Without options you get everything: your facts, all that follows from them, and a
description of the run.

```sh
inference-engine pets.ttl -o complete.nq
```

`complete.nq` is a text file in the N-Quads format, which most RDF tools can load. It has
many small facts that you did not expect, such as "every dog is a dog". They are correct,
and part of the standards. [Choose the rules](../guides/choose-rules.md) shows how to get
fewer.

## Where to go next

You could have worked out these three facts yourself. It gets interesting with more data, where
nobody sees all the steps:

- **[Find a hidden connection](../guides/hidden-connection.md)** combines three sources, and finds
  a problem that none of them mentions.
- [What is inference?](../guides/what-is-inference.md) explains the idea behind it.
- [Add facts to your files](../guides/files.md) covers several files, formats and pipes.
- [Something looks wrong](../guides/troubleshooting.md) helps when you get too much,
  too little or an error.
