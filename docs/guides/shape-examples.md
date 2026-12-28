---
title: Shapes to copy
description: Complete examples of SHACL shapes that check data, each with its data and the problems found.
permalink: /guides/shape-examples/
parent: Guides
nav_order: 14
grapharch:
  subject: urn:inference-engine:docs:guide-shape-examples
---
# Shapes to copy

A *shape* says what your data has to look like, in the W3C language SHACL. Each example here is
complete: some data, the shapes, the command and the problems that it finds. Copy the one that is
closest to your question, and change the names. [Check your data](check-data.md) explains the command
and the report.

| You want to | Example |
| --- | --- |
| Require a value, and only one | [Exactly one name](#exactly-one-name) |
| Allow only some values | [A status from a list](#a-status-from-a-list) |
| Limit numbers, and check how a text is written | [A price above zero and a valid code](#a-price-above-zero-and-a-valid-code) |
| Check what a link leads to | [A customer who is a customer](#a-customer-who-is-a-customer) |
| Allow one thing or another | [A person or a company](#a-person-or-a-company) |
| Compare two properties | [An end after the start](#an-end-after-the-start) |
| Follow several links | [A manager in the same company](#a-manager-in-the-same-company) |
| Find misspelled properties | [Only known properties](#only-known-properties) |
| Find duplicates | [An identifier that is used twice](#an-identifier-that-is-used-twice) |
| Check only some things | [A rule for some things only](#a-rule-for-some-things-only) |
| Require a source | [A source for each statement](#a-source-for-each-statement) |
| Advise, without failing | [A warning for a missing description](#a-warning-for-a-missing-description) |
| Check results and not only data | [Check what rules found](#check-what-rules-found) |

All of them have the same two parts. A shape with `sh:targetClass` says which things to check. A shape
with `sh:path` says which property to look at, and what its values must be.

## Exactly one name

Save this as `people.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:Ann a ex:Person ; ex:name "Ann Lee" .
ex:Bob a ex:Person ; ex:name "Bob", "Robert" .
ex:Eve a ex:Person .
```

Each person has to have one name, and it has to be text. Save this as `name-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

ex:PersonShape sh:targetClass ex:Person ; sh:property ex:NameShape .
ex:NameShape sh:path ex:name ; sh:minCount 1 ; sh:maxCount 1 ; sh:datatype xsd:string ;
  sh:message "A person has exactly one name." .
```

```sh
inference-engine check people.ttl name-shapes.ttl -o report.nq
```

Eve has no name, and Bob has two:

```text
- Violation of a shape: <https://example.org/Eve> <https://example.org/name>: A person has exactly one name.
- Violation of a shape: <https://example.org/Bob> <https://example.org/name>: A person has exactly one name.
```

The message is your `sh:message`. The command ends with status 1, so a CI job fails. For a value that can be
missing, leave out `sh:minCount`.

## A status from a list

Save this as `tickets.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:ticket1 a ex:Ticket ; ex:status "open" .
ex:ticket2 a ex:Ticket ; ex:status "opened" .
```

`sh:in` has the allowed values. Save this as `status-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:TicketShape sh:targetClass ex:Ticket ; sh:property ex:StatusShape .
ex:StatusShape sh:path ex:status ; sh:minCount 1 ; sh:in ("open" "closed") .
```

```sh
inference-engine check tickets.ttl status-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/ticket2> <https://example.org/status> "opened": The value is not in the list of allowed values.
```

A shape without a message gets one from the engine. The values can also be IRIs: `sh:in (ex:Open ex:Closed)`.

## A price above zero and a valid code

Save this as `products.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:pump a ex:Product ; ex:price 250 ; ex:code "PU-1001" .
ex:valve a ex:Product ; ex:price -5 ; ex:code "valve 7" .
```

One shape can have several properties. Save this as `product-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:ProductShape sh:targetClass ex:Product ; sh:property ex:PriceShape, ex:CodeShape .
ex:PriceShape sh:path ex:price ; sh:minExclusive 0 ; sh:message "A price is above zero." .
ex:CodeShape sh:path ex:code ; sh:pattern "^[A-Z]{2}-[0-9]{4}$" ;
  sh:message "A code has two capitals, a dash and four digits." .
```

```sh
inference-engine check products.ttl product-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/valve> <https://example.org/price> "-5"^^<http://www.w3.org/2001/XMLSchema#integer>: A price is above zero.
- Violation of a shape: <https://example.org/valve> <https://example.org/code> "valve 7": A code has two capitals, a dash and four digits.
```

A price from 1 to 1000 has `sh:minInclusive 1 ; sh:maxInclusive 1000`. `sh:minLength` and `sh:maxLength` limit
the length of a text. A product without a price is fine here, as nothing requires one.

## A customer who is a customer

Save this as `orders.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:order1 ex:customer ex:Ann .
ex:order2 ex:customer ex:pump .
ex:order3 ex:customer "Ann" .
ex:Ann a ex:PrivateCustomer .
ex:pump a ex:Product .
```

The customer of an order has to be an IRI, and not a text, and a member of `ex:Customer`. This shape checks
everything that has a customer, as the orders have no class. Save this as `customer-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

ex:PrivateCustomer rdfs:subClassOf ex:Customer .

ex:OrderShape sh:targetSubjectsOf ex:customer ; sh:property ex:CustomerShape .
ex:CustomerShape sh:path ex:customer ; sh:nodeKind sh:IRI ; sh:class ex:Customer .
```

```sh
inference-engine check orders.ttl customer-shapes.ttl -o report.nq
```

A pump is no customer, and a text is neither an IRI nor a customer:

```text
- Violation of a shape: <https://example.org/order2> <https://example.org/customer> <https://example.org/pump>: The value is no instance of <https://example.org/Customer>.
- Violation of a shape: <https://example.org/order3> <https://example.org/customer> "Ann": The value is no instance of <https://example.org/Customer>.
- Violation of a shape: <https://example.org/order3> <https://example.org/customer> "Ann": The value is not of the kind sh:IRI.
```

Ann is fine: a private customer is a customer, by `rdfs:subClassOf`.

## A person or a company

Save this as `contracts.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:contract1 ex:party ex:Ann, ex:Acme .
ex:contract2 ex:party ex:pump .
ex:Ann a ex:Person .
ex:Acme a ex:Company .
ex:pump a ex:Product .
```

`sh:or` has a list of shapes, and a value has to conform to at least one. Save this as `party-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:ContractShape sh:targetSubjectsOf ex:party ; sh:property ex:PartyShape .
ex:PartyShape sh:path ex:party ; sh:or ([ sh:class ex:Person ] [ sh:class ex:Company ]) ;
  sh:message "A party is a person or a company." .
```

```sh
inference-engine check contracts.ttl party-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/contract2> <https://example.org/party> <https://example.org/pump>: A party is a person or a company.
```

`sh:and` needs all shapes of a list, `sh:xone` exactly one, and `sh:not` has a shape that a value must not
conform to. `sh:node` names one shape, so that several others can share it.

## An end after the start

Save this as `projects.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
ex:bridge ex:start "2026-03-01"^^xsd:date ; ex:end "2026-09-30"^^xsd:date .
ex:tunnel ex:start "2026-05-01"^^xsd:date ; ex:end "2025-12-31"^^xsd:date .
```

`sh:lessThan` compares the values of two properties. Save this as `date-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:ProjectShape sh:targetSubjectsOf ex:start ; sh:property ex:StartShape .
ex:StartShape sh:path ex:start ; sh:lessThan ex:end ;
  sh:message "A project starts before it ends." .
```

```sh
inference-engine check projects.ttl date-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/tunnel> <https://example.org/start> "2026-05-01"^^<http://www.w3.org/2001/XMLSchema#date>: A project starts before it ends.
```

There is also `sh:lessThanOrEquals`. `sh:equals` requires that two properties have the same values, and
`sh:disjoint` that they have none in common.

## A manager in the same company

Save this as `staff.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:Ann ex:manager ex:Bob ; ex:worksFor ex:Acme .
ex:Eve ex:manager ex:Bob ; ex:worksFor ex:Globex .
ex:Bob ex:worksFor ex:Acme .
```

A path can have several steps. `( ex:manager ex:worksFor )` goes to the manager, and from there to the company.
Save this as `staff-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:StaffShape sh:targetSubjectsOf ex:manager ; sh:property ex:CompanyShape .
ex:CompanyShape sh:path ( ex:manager ex:worksFor ) ; sh:equals ex:worksFor ;
  sh:message "A manager works for the same company." .
```

```sh
inference-engine check staff.ttl staff-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/Eve> <https://example.org/manager>/<https://example.org/worksFor> <https://example.org/Acme>: A manager works for the same company.
- Violation of a shape: <https://example.org/Eve> <https://example.org/manager>/<https://example.org/worksFor> <https://example.org/Globex>: A manager works for the same company.
```

A path can also go backwards with `[ sh:inversePath ex:manager ]`, and over any number of steps with
`[ sh:zeroOrMorePath ex:partOf ]`.

## Only known properties

A misspelled property is easy to miss. Save this as `cards.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:card1 a ex:Card ; ex:name "Ann" ; ex:phone "+31 20 555 0101" .
ex:card2 a ex:Card ; ex:name "Bob" ; ex:phnoe "+31 20 555 0102" .
```

A closed shape allows only the properties that it has a shape for, and those of `sh:ignoredProperties`. Save this as
`card-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:CardShape sh:targetClass ex:Card ; sh:closed true ; sh:ignoredProperties ( rdf:type ) ;
  sh:property [ sh:path ex:name ], [ sh:path ex:phone ] .
```

```sh
inference-engine check cards.ttl card-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/card2> <https://example.org/phnoe> "+31 20 555 0102": The shape is closed and does not allow this property.
```

## An identifier that is used twice

Save this as `parts.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:bolt a ex:Part ; ex:number 1001 ; ex:maker ex:Acme .
ex:nut a ex:Part ; ex:number 1001 ; ex:maker ex:Globex .
ex:screw a ex:Part ; ex:number 1001 ; ex:maker ex:Acme .
```

Each maker numbers its own parts, so number and maker together must be unique. `sh:uniqueValuesFor` has one property, or
a list of them. Save this as `part-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:PartShape sh:targetClass ex:Part ; sh:uniqueValuesFor ( ex:number ex:maker ) ;
  sh:message "A maker uses a number once." .
```

```sh
inference-engine check parts.ttl part-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/bolt>: A maker uses a number once.
- Violation of a shape: <https://example.org/screw>: A maker uses a number once.
```

A part without any of these values is fine. Add `sh:minCount 1` for the properties to require them.

## A rule for some things only

Save this as `parcels.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:parcel1 a ex:Parcel ; ex:country "NL" .
ex:parcel2 a ex:Parcel ; ex:country "US" .
ex:parcel3 a ex:Parcel ; ex:country "US" ; ex:customsForm ex:form3 .
```

Only parcels to other countries need a customs form. `sh:condition` has a shape, and things that do not conform to it are not
checked. Save this as `parcel-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:ParcelShape sh:targetClass ex:Parcel ; sh:condition ex:Abroad ;
  sh:property [ sh:path ex:customsForm ; sh:minCount 1 ;
    sh:message "A parcel to another country needs a customs form." ] .
ex:Abroad sh:not [ sh:path ex:country ; sh:hasValue "NL" ] .
```

```sh
inference-engine check parcels.ttl parcel-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/parcel2> <https://example.org/customsForm>: A parcel to another country needs a customs form.
```

## A source for each statement

In RDF 1.2 a statement can have annotations. Save this as `facts.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:Acme ex:employees 120 {| ex:source ex:report2026 |} .
ex:Globex ex:employees 80 .
ex:Initech ex:employees 45 {| ex:checkedBy ex:Ann |} .
```

`sh:reifierShape` checks what is said about each statement, and `sh:reificationRequired` requires that something is.
Save this as `source-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:FactShape sh:targetSubjectsOf ex:employees ; sh:property ex:EmployeesShape .
ex:EmployeesShape sh:path ex:employees ; sh:reifierShape ex:SourceShape ; sh:reificationRequired true ;
  sh:message "Say where this number comes from." .
ex:SourceShape a sh:NodeShape ; sh:property [ sh:path ex:source ; sh:minCount 1 ] .
```

```sh
inference-engine check facts.ttl source-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/Globex> <https://example.org/employees> "80"^^<http://www.w3.org/2001/XMLSchema#integer>: Say where this number comes from.
- Violation of a shape: <https://example.org/Initech> <https://example.org/employees> "45"^^<http://www.w3.org/2001/XMLSchema#integer>: Say where this number comes from.
```

## A warning for a missing description

Save this as `datasets.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:sales a ex:Dataset ; ex:title "Sales" .
```

`sh:severity` says how bad it is. Save this as `advice-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:DatasetShape sh:targetClass ex:Dataset ; sh:property ex:DescriptionShape .
ex:DescriptionShape sh:path ex:description ; sh:minCount 1 ; sh:severity sh:Warning ;
  sh:message "A description helps people to find the dataset." .
```

```sh
inference-engine datasets.ttl advice-shapes.ttl -o datasets.nq
```

```text
- Warning of a shape: <https://example.org/sales> <https://example.org/description>: A description helps people to find the dataset.
```

This command has no `check`: shapes also work in a run that writes facts. With `check`, a warning is in the
report, but the status stays 0, so a CI job goes on. To stop at a warning too, add
`--conformance-disallows violation,warning`.

## Write your own check

If no part of SHACL says what you need, write a query that finds what is wrong. Save this as `stays.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
ex:stay1 a ex:Stay ; ex:from "2026-05-01"^^xsd:date ; ex:until "2026-05-04"^^xsd:date .
ex:stay2 a ex:Stay ; ex:from "2026-06-10"^^xsd:date ; ex:until "2026-06-01"^^xsd:date .
```

The shape has a query for each stay, which is `$this`. Save it as `stay-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

ex: sh:declare [ sh:prefix "ex" ; sh:namespace "https://example.org/"^^xsd:anyURI ] .

ex:StayShape sh:targetClass ex:Stay ; sh:sparql [
  sh:prefixes ex: ;
  sh:select "SELECT $this ?value WHERE { $this ex:from ?from ; ex:until ?value FILTER (?value < ?from) }" ;
  sh:message "The stay ends on {?value}, before it starts." ] .
```

```sh
inference-engine check stays.ttl stay-shapes.ttl -o report.nq
```

```text
- Violation of a shape: <https://example.org/stay2> "2026-06-01"^^<http://www.w3.org/2001/XMLSchema#date>: The stay ends on 2026-06-01, before it starts.
```

[SPARQL in shapes](../cli.md#sparql-in-shapes) has what a query can say, and how to give it a name and parameters.

## Check what rules found

Shapes look at the statements of the input, and not at what rules add. To check that too, use
`--shapes-on inferred`.

Save this as `order.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:order1 ex:line ex:line1, ex:line2 .
ex:line1 ex:amount 700 .
ex:line2 ex:amount 450 .
```

This rule adds up the lines of an order. Save it as `total.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?order ex:total ?total } WHERE {
  GROUP BY ?order { ?order ex:line ?line . ?line ex:amount ?amount } [ ?total := SUM(?amount) ]
}
```

And this shape limits the result. Save it as `limit-shapes.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .

ex:LimitShape sh:targetSubjectsOf ex:total ; sh:property ex:TotalShape .
ex:TotalShape sh:path ex:total ; sh:maxInclusive 1000 ;
  sh:message "Orders above 1000 need approval." .
```

```sh
inference-engine check order.ttl limit-shapes.ttl --rules total.srl --shapes-on inferred -o report.nq
```

```text
- Violation of a shape: <https://example.org/order1> <https://example.org/total> "1150"^^<http://www.w3.org/2001/XMLSchema#integer>: Orders above 1000 need approval.
```

## When it does not work

- **The shapes are part of the output.** A shapes file that you give as an input is data too. Give it with
  `--shapes name-shapes.ttl` instead to keep it out.
- **`the shapes cannot be used`.** The command knows
  [most of SHACL](../cli.md#check-data-against-shapes). If a shape needs something else, such as
  `sh:expression`, the command names it and checks with none of the shapes.
- **Nothing is found.** Look for the line with the number of shapes. A shape without a target checks
  nothing, and `sh:targetClass` only finds things that have the class in your data.

## Next

- [Rules to copy](rule-examples.md) — derive new facts from your data.
- [Check data against shapes](../cli.md#check-data-against-shapes) — every supported part of SHACL.
