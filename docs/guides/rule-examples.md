---
title: Rules to copy
description: Complete examples of rules in SPARQL 1.2 RL and in SHACL, each with its data and result.
permalink: /guides/rule-examples/
parent: Guides
nav_order: 13
grapharch:
  subject: urn:inference-engine:docs:guide-rule-examples
---
# Rules to copy

Each example is complete: some data, a rule, the command and the result. Copy the one that is
closest to your question, and change the names. [SPARQL 1.2 RL rules](../sparql-rl.md) explains the
language.

| You want to | Example |
| --- | --- |
| Follow a chain of any length | [Find everybody above a person](#find-everybody-above-a-person) |
| Calculate and add up | [Calculate the total of an order](#calculate-the-total-of-an-order) |
| Compare dates, and see what is missing | [Find overdue invoices](#find-overdue-invoices) |
| Count, and keep only large groups | [Find team leads](#find-team-leads) |
| Find the newest or the largest | [Find the latest manual](#find-the-latest-manual) |
| Fill in a value that is missing | [Give tasks a default priority](#give-tasks-a-default-priority) |
| Translate data into other terms | [Use the names of another vocabulary](#use-the-names-of-another-vocabulary) |
| Turn a link into a thing of its own | [Make a node for each job](#make-a-node-for-each-job) |
| Keep rules with your shapes | [Write the rule in SHACL](#write-the-rule-in-shacl) |

All commands have `--emit inferred`, to write only the new facts, and `--no-metadata`, to leave out the
[description of the run](../cli.md#metadata-about-the-run). Without the two you get your data with the
new facts and that description. To run RDFS and OWL 2 RL as well, write `--rules owl2-rl,` before the
name of the rule file.

## Find everybody above a person

Save this as `staff.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:Ann ex:reportsTo ex:Carl .
ex:Bob ex:reportsTo ex:Carl .
ex:Carl ex:reportsTo ex:Dana .
```

The first rule starts the chain, and the second makes it one step longer. Save them as `above.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?x ex:worksUnder ?y } WHERE { ?x ex:reportsTo ?y }
RULE { ?x ex:worksUnder ?z } WHERE { ?x ex:worksUnder ?y . ?y ex:reportsTo ?z }
```

```sh
inference-engine --rules above.srl --emit inferred --no-metadata staff.ttl
```

```turtle
ex:Ann ex:worksUnder ex:Carl, ex:Dana .
ex:Bob ex:worksUnder ex:Carl, ex:Dana .
ex:Carl ex:worksUnder ex:Dana .
```

A circle in the data does no harm: the rules stop when they find nothing new.

## Calculate the total of an order

Save this as `order.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:order1 ex:line ex:line1, ex:line2 .
ex:line1 ex:price 12 ; ex:quantity 4 .
ex:line2 ex:price 3 ; ex:quantity 10 .
```

One rule calculates the amount of each line, and another adds them up for each order. Save them as `total.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?line ex:amount ?amount } WHERE {
  ?line ex:price ?price ; ex:quantity ?quantity
  SET(?amount := ?price * ?quantity)
}

RULE { ?order ex:total ?total } WHERE {
  GROUP BY ?order { ?order ex:line ?line . ?line ex:amount ?amount } [ ?total := SUM(?amount) ]
}
```

```sh
inference-engine --rules total.srl --emit inferred --no-metadata order.ttl
```

```turtle
ex:line1 ex:amount 48 .
ex:line2 ex:amount 30 .
ex:order1 ex:total 78 .
```

The engine finds all amounts before it adds them up, whatever the order of the rules. A line without a
price has no amount, and the total does not count it. You can [check](shape-examples.md#check-what-rules-found)
that each line has one.

## Find overdue invoices

Save this as `invoices.ttl`:

```turtle
PREFIX ex: <https://example.org/>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>
ex:invoice1 ex:due "2026-11-30"^^xsd:date .
ex:invoice2 ex:due "2026-11-30"^^xsd:date ; ex:paidOn "2026-11-12"^^xsd:date .
ex:invoice3 ex:due "2027-01-31"^^xsd:date .
```

An invoice is overdue if its date has passed and it has no date of payment. Save this as `overdue.srl`:

```sparql
PREFIX ex: <https://example.org/>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>

RULE { ?invoice a ex:Overdue } WHERE {
  ?invoice ex:due ?due
  FILTER(?due < "2026-12-26"^^xsd:date)
  NOT { ?invoice ex:paidOn ?any }
}
```

```sh
inference-engine --rules overdue.srl --emit inferred --no-metadata invoices.ttl
```

```turtle
ex:invoice1 a ex:Overdue .
```

The date is in the rule, so that this example gives the same facts every day. For the date of the run, put
`SET(?today := STRDT(SUBSTR(STR(NOW()), 1, 10), xsd:date))` in front of the `FILTER` and compare with `?today`.
`NOW()` is in UTC.

## Find team leads

Here, a team lead has at least two people. This uses `staff.ttl` from [above](#find-everybody-above-a-person).
Save the rule as `team.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?boss a ex:TeamLead ; ex:teamSize ?n } WHERE {
  GROUP BY ?boss { ?x ex:reportsTo ?boss } [ ?n := COUNT(*) ]
  FILTER(?n >= 2)
}
```

```sh
inference-engine --rules team.srl --emit inferred --no-metadata staff.ttl
```

```turtle
ex:Carl a ex:TeamLead ; ex:teamSize 2 .
```

A `FILTER` after the group tests its result. One inside `{ }` would choose what is counted.

## Find the latest manual

Save this as `manuals.ttl`:

```turtle
PREFIX ex: <https://example.org/>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>
ex:manual1 ex:about ex:Pump ; ex:published "2024-03-01"^^xsd:date .
ex:manual2 ex:about ex:Pump ; ex:published "2026-06-15"^^xsd:date .
ex:manual3 ex:about ex:Valve ; ex:published "2023-09-09"^^xsd:date .
```

The group finds the latest date for each thing, and the last line the manual that has it. Save this as `latest.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?thing ex:latestManual ?manual } WHERE {
  GROUP BY ?thing { ?any ex:about ?thing ; ex:published ?date } [ ?latest := MAX(?date) ]
  ?manual ex:about ?thing ; ex:published ?latest
}
```

```sh
inference-engine --rules latest.srl --emit inferred --no-metadata manuals.ttl
```

```turtle
ex:Pump ex:latestManual ex:manual2 .
ex:Valve ex:latestManual ex:manual3 .
```

Two manuals of the same latest date are both in the result. `MIN` finds the oldest.

## Give tasks a default priority

Save this as `tasks.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:task1 a ex:Task ; ex:priority 5 .
ex:task2 a ex:Task .
```

`NOT GROUND` looks only at your data, and not at what rules concluded. Save this as `default.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?task ex:priority 1 } WHERE {
  ?task a ex:Task
  NOT GROUND { ?task ex:priority ?any }
}
```

```sh
inference-engine --rules default.srl --emit inferred --no-metadata tasks.ttl
```

```turtle
ex:task2 ex:priority 1 .
```

With a plain `NOT` this is an error, because the rule states what it says is absent.

## Use the names of another vocabulary

Save this as `names.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:Ann ex:firstName "Ann" ; ex:lastName "Lee" .
```

This rule states the same in terms of schema.org, and puts the full name together. Save it as `names.srl`:

```sparql
PREFIX ex: <https://example.org/>
PREFIX schema: <https://schema.org/>

RULE {
  ?x a schema:Person ; schema:givenName ?first ; schema:familyName ?last ; schema:name ?name
} WHERE {
  ?x ex:firstName ?first ; ex:lastName ?last
  SET(?name := CONCAT(?first, " ", ?last))
}
```

```sh
inference-engine --rules names.srl --emit inferred --no-metadata names.ttl
```

```turtle
@prefix schema: <https://schema.org/> .
ex:Ann a schema:Person ;
  schema:givenName "Ann" ; schema:familyName "Lee" ; schema:name "Ann Lee" .
```

Somebody without a last name gets none of these facts, as a rule needs all its patterns. Write a rule for
each property if that matters.

## Make a node for each job

A link between two things has no place for a start date or a salary. A thing of its own has.
Save this as `jobs.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:Ann ex:worksFor ex:Acme .
ex:Bob ex:worksFor ex:Initech .
```

`[]` is a new node for each match. Save this as `jobs.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { [] a ex:Employment ; ex:employee ?who ; ex:employer ?company } WHERE {
  ?who ex:worksFor ?company
}
```

```sh
inference-engine --rules jobs.srl --no-metadata jobs.ttl -o jobs.nq
```

Ask for the new nodes:

```sparql
SELECT ?who ?company WHERE {
  ?job a <https://example.org/Employment> ;
    <https://example.org/employee> ?who ; <https://example.org/employer> ?company
}
```

```text
<https://example.org/Ann> <https://example.org/Acme>
<https://example.org/Bob> <https://example.org/Initech>
```

## Write the rule in SHACL

If you already have SHACL shapes, a rule can be part of them, and no other language is needed than
SPARQL. Save this as `family.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:Ann a ex:Person ; ex:firstName "Ann" ; ex:lastName "Lee" ; ex:parent ex:Carl .
ex:Carl a ex:Person ; ex:firstName "Carl" ; ex:lastName "Lee" ; ex:parent ex:Dana .
```

The first rule belongs to a shape, so it runs for each person, who is `$this`. The second stands alone.
Save them as `family-rules.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:Names a sh:ShapesGraph ;
  sh:declare [ sh:prefix "ex" ; sh:namespace "https://example.org/" ] .

ex:PersonShape sh:targetClass ex:Person ; sh:rule ex:FullName .
ex:FullName a sh:SPARQLRule ; sh:construct """
  CONSTRUCT { $this ex:fullName ?name }
  WHERE {
    $this ex:firstName ?first ; ex:lastName ?last .
    BIND (CONCAT(?first, " ", ?last) AS ?name)
  }""" .
ex:Grandparent a sh:SPARQLRule ; sh:construct """
  CONSTRUCT { ?x ex:grandparent ?z }
  WHERE { ?x ex:parent ?y . ?y ex:parent ?z }""" .
```

`--shapes` keeps the rules out of the data, and `--rules none` leaves out RDFS and OWL 2 RL:

```sh
inference-engine --rules none --shapes family-rules.ttl --emit inferred --no-metadata family.ttl
```

```turtle
ex:Ann ex:fullName "Ann Lee" ; ex:grandparent ex:Dana .
ex:Carl ex:fullName "Carl Lee" .
```

[Rules in SHACL](../cli.md#rules-in-shacl) says what they can have.

## Next

- [Shapes to copy](shape-examples.md) — check your data, or what your rules found.
- [SPARQL 1.2 RL rules](../sparql-rl.md) — the language, and what is not there yet.
- [Use it from Python or Node.js](python-and-node.md) — run rules from a program.
