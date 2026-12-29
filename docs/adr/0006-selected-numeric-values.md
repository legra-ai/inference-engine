---
title: Selected numeric values
permalink: /architecture/selected-numeric-values/
nav_order: 20
grapharch:
  subject: urn:inference-engine:docs:selected-numeric-values
---
# ADR 0006: Selected numeric values

## Context

`"01"^^xsd:integer` and `"1.0"^^xsd:decimal` are two RDF terms with one value. A graph can follow from another because of that,
and a "does not follow" that compares terms can be wrong. The
[datatype map](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/#D_interpretations) says which lexical forms have which values.
[ADR 0008](0008-selected-datatype-catalogue.md) decides which datatypes can be in it, and who owns their semantics.

## Decision

### Comparison

- Selected literals are compared by exact value identity. Integer and decimal forms of one number are one value, and int,
  integer and decimal never conflict. Signed zeros of float and double are distinct, each of these spaces has one NaN, and the
  float, double and decimal spaces are disjoint. IEEE equality is never used, and no number is parsed by conversion to
  floating point.
- No XML whitespace facet is applied to the lexical form of an RDF literal.
- XML literals are equal if their normalized DOM fragments are. Only invalid content is ill-typed.
- Comparison changes no assertion, term, datatype IRI or provenance. Exact simple entailment and literal-free refutation
  compare terms, not values.
- A target blank node has one assignment throughout a proof. Values inside triple terms are compared too, and quoted
  triples are never asserted.
- An index by identity is not used where it can miss an equal value with another term.

### What a result means

- A match by value proves the target. No match is inconclusive: it proves neither consistency nor non-entailment.
- A refutation with values admits selected literals only as objects of asserted triples. Other literals, and literals inside
  triple terms, are outside it. An ill-typed form is never a countermodel.
- Consistency under a selected map extends the model of [ADR 0005](0005-default-map-source-consistency.md). The source can
  declare selected datatypes and true inclusions between them. Range restrictions to a selected datatype and other
  constraints on fixed classes are outside this proof. Preparation of other sources can find contradictions, but finding none
  is inconclusive, and the target takes no part in it.

### Schema decisions

- `Rdfs12SchemaEntailment::run_selected` decides literal-free RDFS requests under a selected map. The source can also use
  datatype classes in typings, domains and ranges.
- A resource that the closure types by datatypes denotes a value of all of them. Typings without a common value, or a
  datatype typed as a value, make the source inconsistent. A resource typed only by `rdfs:Literal` denotes itself.
- If resources cannot all have values of their own, every case of values is closed separately and must have the target.
- Only a case that equates a triple term, a name of RDF, RDFS or XSD, or a part of a triple term typed by a datatype is
  unsupported.
- Subproperty is intensional: a missing path between two ordinary named properties does not follow, even if every value of
  the first is one of the second.

### Limits

- Values are read on demand and to the end. Memory does not depend on the size of the graph.
- One budget of bytes and one of work cover all repeated reads. Exhaustion, a storage error, cancellation or a capacity of the
  interpreter is an error, never a verdict or evidence of an ill-typed literal.

## Alternatives

For sources with datatypes in the schema:

- **Refuse them.** Then a request that can be decided gets no answer.
- **Match every assignment of values against one closure**, as in the RDF regime
  ([ADR 0007](0007-rdf-entailment-regime.md)). This is wrong under RDFS, because an equated property or class changes which
  rules apply.

## Consequences

- Matching by value scans the source where matching by term can probe an index.
- The number of value cases can grow fast, so it has a limit.

[Design](../design/numeric-values.md) explains how it works.
