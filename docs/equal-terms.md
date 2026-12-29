---
title: Equal terms (owl:sameAs)
permalink: /equal-terms/
parent: Guides
nav_order: 7
grapharch:
  subject: urn:inference-engine:docs:equal-terms
---
# Work with equal terms (`owl:sameAs`)

One person, place or product often has several names in RDF data, because the data
comes from several sources. The property `owl:sameAs` says that two names mean the
same thing. The command then combines what is known under each name.

This is on by default. If nothing in your data says that names are equal, your output
is the same as without it.

The same goes for values. `1` and `01` are two ways to write one number, and the rules
[take them as one](#values-that-are-written-in-several-ways).

## A small example

One source knows where Anna works. Another knows how old she is, and calls her
A_Smith. The last line says that both names are for one person.

`people.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:Anna ex:worksFor ex:Acme .
ex:A_Smith ex:age 42 .
ex:Anna owl:sameAs ex:A_Smith .
```

```sh
inference-engine --no-metadata --rules owl-equality people.ttl
```

The output has these statements, here with short names:

```turtle
ex:Anna ex:worksFor ex:Acme .
ex:A_Smith ex:age 42 .
ex:Anna owl:sameAs ex:A_Smith .
ex:A_Smith ex:worksFor ex:Acme .
```

The first three are yours, unchanged. The last one is new. The command chose one of
the two names, `ex:A_Smith`, and gave it everything that is known about either.

The examples on this page use `--rules owl-equality` to keep the output short.
Without it you get the same statements, and the other facts that the default rules
infer.

## Three forms of output

`--same-as` selects how equal terms are written.

### `linked`, the default

This is the form above. It has:

- each statement of your input, as you wrote it;
- all facts, given and inferred, under the one chosen name;
- a link `owl:sameAs` from each other name to the chosen name.

No statement is written twice, also not with another spelling of a value.

### `compact`

Your own statements are written with the chosen name as well. Each fact is there
once. Values keep the spelling that you gave them.

```sh
inference-engine --no-metadata --rules owl-equality --same-as compact people.ttl
```

```turtle
ex:A_Smith ex:worksFor ex:Acme .
ex:A_Smith ex:age 42 .
ex:Anna owl:sameAs ex:A_Smith .
```

### `expanded`

Each fact is written for each name, and for each spelling of a value that the graph has.

```sh
inference-engine --no-metadata --rules owl-equality --same-as expanded people.ttl
```

```turtle
ex:Anna ex:worksFor ex:Acme .
ex:Anna ex:age 42 .
ex:A_Smith ex:worksFor ex:Acme .
ex:A_Smith ex:age 42 .
ex:Anna owl:sameAs ex:A_Smith .
ex:A_Smith owl:sameAs ex:Anna .
ex:Anna owl:sameAs ex:Anna .
ex:A_Smith owl:sameAs ex:A_Smith .
ex:Acme owl:sameAs ex:Acme .
ex:worksFor owl:sameAs ex:worksFor .
ex:age owl:sameAs ex:age .
owl:sameAs owl:sameAs owl:sameAs .
```

The last lines look odd, but they are part of the standard: every term is equal to
itself.

### Which one to choose

| You want to | Use |
| --- | --- |
| Keep your own statements, and find everything about a thing in one place | `linked` |
| Count or list things, with each thing there once | `compact` |
| Use a tool that does not know `owl:sameAs`, on data where few names are equal | `expanded` |

The three forms say the same. `linked` and `compact` only leave to the reader what
the links already say.

### Only the given or only the inferred facts

- `--emit asserted` writes your statements as you wrote them.
- `--emit inferred` writes the rest: the facts under the chosen name that your input
  does not have in the same words, and the links.
- `--emit all`, the default, writes both.

```sh
inference-engine --no-metadata --rules owl-equality --emit inferred people.ttl
```

```turtle
ex:A_Smith ex:worksFor ex:Acme .
```

Nobody wrote this fact about `ex:A_Smith`, so it counts as inferred.

Named graphs are kept apart. Names that are equal in one graph are not equal in
another, and the chosen name can differ between graphs.

## Query the default form

Ask with any of the names, and follow the link with `owl:sameAs?`. The question mark
means: take the link if there is one.

```sh
inference-engine --no-metadata --rules owl-equality people.ttl
```

```sparql
PREFIX ex: <https://example.org/>
PREFIX owl: <http://www.w3.org/2002/07/owl#>

SELECT DISTINCT ?employer ?age WHERE {
  ex:Anna owl:sameAs? ?person .
  ?person ex:worksFor ?employer ; ex:age ?age .
}
```

```text
<https://example.org/Acme> 42
```

One step is enough, because every other name links to the chosen one directly.

- Follow the link for each name that you write in the query, also for an object:
  `ex:Acme owl:sameAs? ?company . ?person ex:worksFor ?company .`
- Variables need nothing extra. All facts are there under the chosen names, so they
  fit together.
- Use `DISTINCT`. Your own statements are there too, so an answer can be found in two
  ways.
- Do not count with this form. Anna is there under two names. Use
  `--same-as compact` to count.
- Resolve [contradictions](#contradictions) first. A link that was refused is still
  among your statements, and a query would follow it.

In the compact form a name that is not chosen has only its link, so this counts each
person once:

```sh
inference-engine --no-metadata --rules owl-equality --same-as compact people.ttl
```

```sparql
PREFIX ex: <https://example.org/>

SELECT (COUNT(DISTINCT ?person) AS ?people) WHERE {
  ?person ex:worksFor|ex:age ?anything .
}
```

```text
1
```

## What else makes terms equal

Some statements in an ontology make terms equal without any `owl:sameAs` in your data.

- An **inverse functional property** has a value that belongs to one thing only, such
  as a personal mailbox. Two things with the same value are the same thing.
- A **functional property** has one value for each thing, such as a place of birth. Two
  values for the same thing are the same value.
- A **restriction to one value** (`owl:maxCardinality` or `owl:maxQualifiedCardinality`
  with the value 1) says the same, but only for members of its class.
- A **key** (`owl:hasKey`) is a list of properties. Members of the class that share a value
  for each of them are the same thing. A member without a value for one of the properties
  is not combined with any other. A key can have any number of properties, and its members can
  share several values for each.
  If your data says that some of them are different, a key with very many combinations of shared values is compared in
  another way. Then the report can name other statements, and other names can be combined, but only as the rules allow.

The value can be written in [several ways](#values-that-are-written-in-several-ways). Two
members whose keys have the numbers `7` and `7.0` are combined.

`register.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:email a owl:InverseFunctionalProperty .
ex:birthPlace a owl:FunctionalProperty .

ex:Anna ex:email "anna@example.org" .
ex:A_Smith ex:email "anna@example.org" .
ex:Anna ex:birthPlace ex:Leiden , ex:Leyden .
```

```sh
inference-engine --no-metadata --rules owl-equality --emit inferred register.ttl
```

```turtle
ex:Anna owl:sameAs ex:A_Smith .
ex:Leyden owl:sameAs ex:Leiden .
ex:A_Smith ex:birthPlace ex:Leiden .
```

Look at the vocabularies that you load. The FOAF vocabulary, for example, says that
`foaf:mbox` and `foaf:homepage` are inverse functional. If you load it together
with your data, people with the same mailbox become one person. The command only uses
what is in its input. It does not fetch a vocabulary.

### Names that were combined

Because you did not ask for it in so many words, the command tells you when a property
or key made names equal:

```sh
inference-engine --no-metadata --rules owl-equality register.ttl
```

```text
2 names combined because of the property <https://example.org/birthPlace>
2 names combined because of the property <https://example.org/email>
```

A key is shown by its properties, as in `because of the key <https://example.org/name>,
<https://example.org/birthDate>`, and a restriction by the property that it is about, as
in `because of a restriction to one value of <https://example.org/birthPlace>`. A key with more than 32
properties is shown by the first five, and how many more there are.

It lists the five reasons with the most names, and how many others there are. It never
shows the value that the names share, which can be personal. Names that your own
`owl:sameAs` statements make equal are not counted.

This is information and not an error: the exit status stays the same, also with
`--strict`, and `--quiet` leaves it out. To check it, look for the `owl:sameAs` links in
the output of `--emit inferred`, as above. If the names are not the same thing:

- correct the data, if one of the values is wrong;
- use another property for a value that several things can share, such as an office mailbox;
- leave out the statement that the property is functional or inverse functional, the
  restriction to one value, or the key;
- state `owl:differentFrom` between two names, or list all names that differ from each other in
  an `owl:AllDifferent`. They then stay apart, and are reported as a
  [contradiction](#contradictions);
- or keep all names apart with `--rules rdfs,owl-relational,owl-consistency`, which is the
  default without `owl-equality`.

## Values that are written in several ways

Files from different tools write numbers and dates differently. The number one can be `1`,
`01` or `1.0`. The rules take these as one value, wherever they compare values:

- things that share a value of an inverse functional property or a key are combined;
- a class with `owl:hasValue 5` has the members with `05`;
- a contradiction is found, such as one person who likes `3` and hates `03` while nobody can
  do both.

`parts.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:code a owl:InverseFunctionalProperty .
ex:Bolt ex:code 7 .
ex:Screw ex:code 7.0 ; ex:length 30 .
```

```sh
inference-engine --no-metadata --rules owl-equality --emit inferred parts.ttl
```

```turtle
ex:Screw owl:sameAs ex:Bolt .
ex:Bolt ex:length 30 .
```

**Your statements keep their spelling.** If you wrote `7.0`, the output has `7.0`. An
inferred fact is written with one spelling: the first in alphabetical order of those in the
graph. It is left out if one of your statements says the same with another spelling. Two
statements of your own that differ only in the spelling both stay. Only the `expanded` form
has every fact with every spelling.

A line on stderr tells how many values have several spellings. It is information and no
error, and `--quiet` leaves it out. The line is only there if a selected rule, the output
form, or shapes on inferred facts can tell the spellings apart.

**Shapes with `--shapes-on inferred` see one value.** `sh:hasValue 5` then holds for `05` too, and `5` and `05` count as
one for `sh:maxCount`. SPARQL in shapes finds `05` for `5` as well. Only a text that a query calculates
with a datatype such as `xsd:token` does not find the same text without it. The report and the values in its messages have the spelling that inferred
facts have, whatever the form of the output is.
Shapes on stated facts, which is the default, compare the text: `5` and `05` are two values there.

```text
1 value is written in several ways, as 1 and 01 are; the rules take each as one value
```

### Which numbers are the same

`--numeric-identity` selects this:

| Policy | These are the same number |
| --- | --- |
| `xsd-strict` | `1` and `01`, if both have the same datatype. The `xsd:int` 1 and the `xsd:integer` 1 are two numbers. |
| `xsd-value-spaces`, the default | Also `1` and `1.0`, and all types that come from `xsd:decimal`, such as `xsd:integer` and `xsd:int`. The types `xsd:float` and `xsd:double` have numbers of their own. This is what OWL 2 RL says. |
| `exact-number` | Every datatype with the same exact number, so also the `xsd:double` 1. The decimal `0.1` and the double `0.1` are still two numbers, because the double is rounded. |

With another policy than the default the result is not that of OWL 2 RL. The
[run metadata](cli.md) names the policy.

For values that are no numbers there is nothing to select:

- `true` and `1` are the same `xsd:boolean`.
- `12:00:00Z` and `13:00:00+01:00` are the same moment, but two values.
- `"a"@en` and `"a"@de` are two values.
- A literal with a mistake, such as `"one"^^xsd:integer`, is only equal to itself. So is one
  of a datatype that the command does not know, or that `--ignore-datatype` names.

The command never writes that two values are different (`owl:differentFrom`), although the
standard has a rule for it (`dt-diff`). It would be a statement for each pair of values in
your data, and says nothing that the values do not say themselves. Such statements in your
input stay, and are checked.

## Common mistakes

`owl:sameAs` is a strong statement. *Everything* about one name is then true for the
other.

**"Similar" or "related" is not "the same".** If you link a city to the municipality
around it, the city gets the area and the number of inhabitants of the
municipality. Use a weaker link instead. The command infers nothing about equality
from these:

| You mean | Use |
| --- | --- |
| Two concepts can stand in for each other in most uses | `skos:exactMatch` |
| Two concepts are close | `skos:closeMatch` |
| There is more to read there | `rdfs:seeAlso` |
| This is a version or a special case of that | `prov:specializationOf` |

**A shared mailbox is not a personal one.** Two people who share
`support@example.org` become one person if the property is inverse functional. Record
a shared address with another property.

**A property is called functional, but the data has several values.** Two different
names then become one thing. Two different numbers or dates cannot, and are reported.

## Contradictions

Some terms cannot be equal:

- terms that `owl:differentFrom` or an `owl:AllDifferent` keeps apart;
- two literals with [different values](#which-numbers-are-the-same), such as 41 and 42;
- two names that RDF itself defines, such as `xsd:integer` and `xsd:string`.

Here two people share a mailbox, and someone has stated that they are different:

`contacts.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:email a owl:InverseFunctionalProperty .
ex:Carla ex:email "support@example.org" .
ex:Dev ex:email "support@example.org" .
ex:Carla owl:differentFrom ex:Dev .
```

```sh
inference-engine --rules owl-equality contacts.ttl
```

The command does not make them equal. It goes on with everything else, ends with
status 0, and reports on stderr:

```text
1 data quality finding; conflicting facts were not derived
1 equality of terms stated to be different
```

The output ends with a report that names the statement that caused it. This query
lists the causes:

```sparql
PREFIX sh: <http://www.w3.org/ns/shacl#>

SELECT ?subject ?property ?value ?message WHERE {
  GRAPH ?run {
    ?result sh:focusNode ?subject ; sh:resultPath ?property ;
      sh:value ?value ; sh:resultMessage ?message .
  }
}
```

```text
<https://example.org/Dev> <https://example.org/email> "support@example.org" "The statement makes two terms equal that are stated to be different. It makes <https://example.org/Carla> and <https://example.org/Dev> equal."
```

Subject, property and value are the statement itself. The message names the two things with the
same mailbox. If many things share it that are all different, each term is shown with the first term that it cannot
equal. So you see every such thing, but not all pairs.

With `--strict` the run ends with status 1 at the first contradiction, and stderr
names the statement and both terms:

```sh
inference-engine --no-metadata --strict --rules owl-equality contacts.ttl
```

```text
inconsistent: <https://example.org/Dev> <https://example.org/email> "support@example.org" makes <https://example.org/Carla> and <https://example.org/Dev> equal, which are stated to be different
```

The statement that is reported is the one that could not be used. The mistake can
also be in an earlier one. If A is the same as B, B the same as C, and A is
different from C, then any of the three can be wrong. The statements that come first in
the input are mostly the ones that are kept.

## Which name is chosen

The command takes the first of these that a group of equal terms has:

1. a name from RDF, RDFS, OWL or XSD;
2. an IRI;
3. a blank node.

If there are several, it takes the first in alphabetical order. So the choice does not
depend on the order of your statements, the memory or the number of processors. You
cannot select it yourself.

A group with only blank nodes also gets one of them. Labels of blank nodes depend on
the order of the files, and can change from run to run, so do not refer to them.

A literal, such as `"Anna"`, cannot be the subject of a statement in RDF. If a literal
is equal to an IRI, the link goes from the IRI to the literal. If several literals
are equal to it, there is a link to the first in alphabetical order, or to each of them in the
`compact` form, which has the literals in no other place.

## Size and time

If nothing in your data can make names equal, equality costs nothing. If a rule can tell
two spellings of a value apart, or shapes see inferred facts, the command sorts the values once. The `linked` and
`compact` forms stay close to the size of the output without equality. The `expanded`
form grows with the square of a group: `n` equal names have `n × n` links, and `n` copies
of each other fact.

These are the statements written and the processor time, with all the default rules, on
a workstation with 16 cores. The elapsed time is shorter, as all cores work together.

| Input | Equality off | `linked` | `compact` | `expanded` |
| --- | --- | --- | --- | --- |
| 1 million statements, no equal terms | 5.21 million, 11.1 s | the same, 11.0 s | the same | 5.38 million |
| 1 million statements, 1% of the terms in groups of 2 to 5 | 5.21 million, 10.9 s | 5.25 million, 11.8 s | 5.19 million, 11.7 s | 5.71 million, 12.4 s |
| 1.65 million statements, all things in groups of 2 to 5 | 3.20 million, 3.7 s | 3.19 million, 4.7 s | 1.96 million, 4.2 s | 14.46 million, 8.9 s |
| One group of 3,000 names | 6,011, 0.04 s | 6,011, 0.06 s | 3,012, 0.06 s | 9.01 million, 1.8 s |
| One group of 1 million names | 2.00 million, 3.1 s | 2.00 million, 3.7 s | 1.00 million, 3.2 s | about 1,000,000 million |

- With 256 MiB of memory, `linked` completes on all of these inputs.
- Loading a vocabulary with a functional or inverse functional property switches
  equality on, even if it makes nothing equal. That took 9% to 11% more processor
  time and 7% to 10% more memory.
- The inferred statements of a graph then come at the end, and not step by step,
  because a later step can still change the chosen name. Your own statements are always
  written while they are read, except with `compact`.
- `--max-inferred` stops a run that would write too much. The run then fails, and
  what it wrote before is not complete.

## Turn it off

Select the other default rules yourself:

```sh
inference-engine --no-metadata --rules rdfs,owl-relational --emit inferred people.ttl
```

`owl:sameAs` is then a property like any other. The [command-line guide](cli.md) has
all options, and [ADR 0017](adr/0017-owl2-rl-beyond-the-relational-core.md) explains
how it works inside.
