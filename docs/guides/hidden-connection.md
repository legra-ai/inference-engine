---
title: Find a hidden connection
description: Combine three sources with inference-engine and find what none of them says.
permalink: /guides/hidden-connection/
parent: Guides
nav_order: 3
grapharch:
  subject: urn:inference-engine:docs:hidden-connection
---
# Find a hidden connection

Can you do business with this supplier? Three sources each know a part of the answer, and none
of them mentions a problem. In this guide you combine them, and find one.

The companies, people and numbers are made up.

## The three sources

Your own list has the supplier.

`suppliers.ttl`:

```turtle
@prefix ex: <https://example.org/> .

ex:AcmeParts a ex:Supplier ;
    ex:registrationNumber "4471" .
```

The company register knows who owns what. It has its own name for your supplier.

`register.ttl`:

```turtle
@prefix ex: <https://example.org/> .

ex:Company4471 ex:registrationNumber "4471" ;
    ex:ownedBy ex:Company9020 .
ex:Company9020 ex:ownedBy ex:J_Doe .
ex:J_Doe ex:passportNumber "X208" .
```

The sanctions list has a person, under yet another name.

`sanctions.ttl`:

```turtle
@prefix ex: <https://example.org/> .

ex:John_Doe a ex:SanctionedPerson ;
    ex:passportNumber "X208" .
```

A search in these files for sanctioned suppliers finds nothing. The supplier and the person do
not occur in the same file, and no name occurs in two of them.

## Say what the words mean

This is the only part that takes thought, and you do it once.

`meaning.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

# The same number means the same company, or the same person.
ex:registrationNumber a owl:InverseFunctionalProperty .
ex:passportNumber a owl:InverseFunctionalProperty .

# Who owns something controls it, and also what that controls.
ex:ownedBy rdfs:subPropertyOf ex:controlledBy .
ex:controlledBy a owl:TransitiveProperty .

# The group of everything that a sanctioned person controls.
ex:ControlledBySanctionedPerson a owl:Restriction ;
    owl:onProperty ex:controlledBy ;
    owl:someValuesFrom ex:SanctionedPerson .
```

## Combine them

```sh
inference-engine suppliers.ttl register.ttl sanctions.ttl meaning.ttl --no-metadata -o combined.nq
```

Now ask which suppliers a sanctioned person controls, and who that is. Any tool that supports
SPARQL can load `combined.nq` and run this:

```sparql
PREFIX ex: <https://example.org/>
SELECT ?supplier ?person WHERE {
  ?supplier a ex:Supplier, ex:ControlledBySanctionedPerson ;
    ex:controlledBy ?person .
  ?person a ex:SanctionedPerson .
}
```

```text
<https://example.org/AcmeParts> <https://example.org/J_Doe>
```

## How it got there

1. Acme Parts and company 4471 have the same registration number, so they are one company.
2. So company 9020 owns Acme Parts, and J. Doe owns company 9020.
3. Owners control what they own, also through other companies. So J. Doe controls Acme Parts.
4. J. Doe and John Doe have the same passport number, so they are one person.
5. John Doe is on the sanctions list. So a sanctioned person controls Acme Parts.

Each step is simple. The value is that all of them are taken, for every company and every
person, however long the chain is. Add a thousand suppliers or five more owners in between, and
`meaning.ttl` stays the same.

## Why not just write a query?

You can write one that follows the owners and compares the numbers. But then each query, report
and program has to know these rules, and repeat them. Here the rules are in one file that you can
read, check and reuse, and the queries stay short.

## Use it on your own data

- **Does a number really identify one thing?** If two people share a "unique" number by mistake,
  they become one person. [Work with equal terms](../equal-terms.md) shows how to notice and prevent
  that.
- **A result is a reason to look, not a verdict.** It is as good as the sources.
- **Other questions have the same shape:** which products contain a recalled part, which
  systems depend on a failing server, or who can reach a file through groups within groups.
