---
title: Default-map source consistency
permalink: /architecture/default-map-source-consistency/
nav_order: 19
grapharch:
  subject: urn:inference-engine:docs:default-map-source-consistency
---
# ADR 0005: Default-map source consistency

## Context

A source is consistent if an
[RDF 1.2 RDFS interpretation](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/) satisfies it. Finding no contradiction does not
prove that. A proof needs a model. The [ordinary-schema model](../rdfs-schema.md) is one for sources without literals.

## Decision

The consistency check for sources with an ordinary schema proves that a model exists, by complete admission of the source and
inspection of its literals as a stream.

- **The claim.** Every completely admitted source whose recognized literals are well-typed has a model, so it is consistent. A
  recognized ill-typed literal, also inside a triple term, makes the source inconsistent.
- **The scope.** The datatype map has the mandatory `xsd:string`, `rdf:langString` and `rdf:dirLangString`. More datatypes need
  an explicit map and a procedure of their own ([ADR 0006](0006-selected-numeric-values.md)). Literals are admitted as
  objects, also inside triple terms. Literals as subject or predicate are excluded. The schema has the same boundaries as for
  structural decisions. A source outside this grammar gets no verdict.
- **Other datatypes.** A literal of an unrecognized datatype has an unknown value, and its lexical form is not checked. The
  datatype of a literal declares nothing and does not enlarge the map.
- **No conclusion about entailment.** Two terms can have one value, so a model with literals does not justify a "does not
  follow" that compares terms. Those procedures keep their own conditions for literals.
- **Complete reads.** Both verdicts need the source and every inspected literal read to the end, and a last check for
  cancellation. A later failure invalidates what was found before.
- **Limits.** Memory is bounded, and one budget of bytes covers all literals, also repeated and unrecognized ones. The check
  runs no rules, needs no scratch and publishes nothing.

`rdf-reasoning` owns the recognized datatypes and their lexical semantics, on the character and value rules of the shared XSD
helpers. The engine reuses the shared validator. It has no second parser for datatypes and does not normalize asserted terms.
The caller owns the immutability of the snapshots and keeps the identity of the graph and the implementation with a report.

## Alternatives

- **Compute the closure and look for contradictions.** Finding none is no proof of consistency.

## Consequences

- A user gets a proof of consistency from one pass over the source, but only for the admitted grammar.
- A report that is stored and read back is an observation, not an independently verified proof.

[Design](../design/numeric-values.md#consistency-under-the-default-map) explains how it works, with the argument
[why the model exists](../design/numeric-values.md#why-the-model-exists).
