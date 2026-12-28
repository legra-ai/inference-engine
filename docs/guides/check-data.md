---
title: Check your data
description: Find invalid values in RDF data with inference-engine, by hand or in CI.
permalink: /guides/check-data/
parent: Guides
nav_order: 8
grapharch:
  subject: urn:inference-engine:docs:check-data
---
# Check your data

While it infers facts, the command also finds values that cannot be right, and facts that
contradict each other.

`ages.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
ex:Fido ex:age "seven"^^xsd:integer .
ex:Rex ex:age 4 .
```

The first line says that "seven" is a whole number. It is not; `7` would be.

```sh
inference-engine ages.ttl -o checked.nq
```

The command finishes as usual, and tells you:

```text
1 data quality finding; conflicting facts were not derived
1 literal without a valid lexical form
- Invalid literal: <https://example.org/Fido> <https://example.org/age> "seven"^^<http://www.w3.org/2001/XMLSchema#integer>
```

It lists the first 10 problems like this. Because many people may read such messages, it leaves
out values that look like personal data, such as an e-mail address.

## See which values are wrong

The output has a report in a graph of its own. It uses SHACL, the standard for such reports,
so other tools can read it. This SPARQL query lists the errors:

```sparql
PREFIX sh: <http://www.w3.org/ns/shacl#>
SELECT ?thing ?value ?message WHERE {
  GRAPH ?report {
    ?error a sh:ValidationResult ;
      sh:focusNode ?thing ;
      sh:value ?value ;
      sh:resultMessage ?message .
  }
}
```

It finds:

```text
<https://example.org/Fido> "seven"^^<http://www.w3.org/2001/XMLSchema#integer> "The lexical form is not valid for <http://www.w3.org/2001/XMLSchema#integer>."
```

Each error also has a kind, in `sh:sourceConstraintComponent`. The
[Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md)
explains every kind, and SHACL itself defines the kind of this one. Other tools use the same
names, so you can combine their reports.

To keep the report out of your data, write it to its own file:

```sh
inference-engine ages.ttl --metadata-output report.ttl -o facts.nq
```

## Facts that contradict each other

Suppose your schema says that nothing is both a cat and a dog, with `owl:disjointWith`. Tom is a
dog in one file and a kitten in another, and every kitten is a cat. The command then reports a
member of two disjoint classes, in the same report.

Your facts and what follows from them stay as they are, because the command cannot know which
of them is wrong. [Facts that contradict each other](../cli.md#facts-that-contradict-each-other)
lists every kind.

## Only check

If you do not need the facts, put `check` first:

```sh
inference-engine check ages.ttl -o report.nq
```

It finds the same problems, but writes only the report. It also fails if there is a problem:
the exit status is 1 for wrong data, 2 if the check itself could not run, and 0 if all is well.

That suits an automatic check. This GitHub Actions workflow refuses a change that adds a wrong
value:

```yaml
name: Check data
on: [push, pull_request]
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: astral-sh/setup-uv@v10.4.2
      - run: uvx inference-engine check data/*.ttl -o report.nq
```

## Say what your data needs

The rules know when two facts contradict each other. They do not know that every person needs an
e-mail address, as nothing in the data says so. You can say it with *shapes*, in the W3C language
SHACL.

Save this as `people.ttl`:

```turtle
@prefix ex: <https://example.org/> .

ex:Ann a ex:Person ; ex:email "ann@example.org" .
ex:Bob a ex:Person .
```

Save this as `shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:PersonShape sh:targetClass ex:Person ; sh:property ex:EmailShape .
ex:EmailShape sh:path ex:email ; sh:minCount 1 ; sh:message "A person needs an e-mail address." .
```

The first shape is for every person. The second says that there has to be at least one e-mail
address. Give both files to the command:

```sh
inference-engine check people.ttl shapes.ttl -o report.nq
```

Bob has none:

```text
2 shapes checked against the stated facts
- Violation of a shape: <https://example.org/Bob> <https://example.org/email>: A person needs an e-mail address.
```

Shapes look at what your files say, and not at what the rules add. Otherwise a rule could hide the
mistake that a shape looks for. With `--shapes-on inferred` they see both.

The command knows all of SHACL Core 1.0, and most of the draft of 1.2. If your shapes need something else, it says what,
and checks with none of them. The [reference](../cli.md#check-data-against-shapes) has the list, and [Shapes to copy](shape-examples.md) has more examples.

## Get only the results of your shapes

A report also has what the rules of RDFS and OWL find, such as an invalid value. Suppose you compare the report with the one of another
SHACL validator, which knows only shapes. Then choose rules that find no mistakes themselves:

```sh
inference-engine check people.ttl shapes.ttl --rules rdfs-core -o shapes-report.nq
```

The results are now exactly those of SHACL. `sh:conforms` is as SHACL 1.2 defines it: results with
the severity `sh:Debug`, `sh:Trace` or one of your own leave it true. In SHACL 1.0 any result makes it false. Add
`--conformance-disallows any` for that.

If there is something to say about the check itself, the report has a [note](../cli.md#notes-in-the-report). Notes are not
results, so other tools skip them.

## What it checks

- Values that do not fit their type, such as the 31st of February as a date.
- Values outside the range that your schema gives a property.
- Names that are said to be [equal](../equal-terms.md) and different at the same time.
- Members of two classes that have no members in common, relations in both directions where only
  one is possible, and other [contradictions](../cli.md#facts-that-contradict-each-other).

It checks whether something is missing, or occurs too often, only if a shape says so.
