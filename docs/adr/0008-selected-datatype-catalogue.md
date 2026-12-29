---
title: Selected datatype catalogue
permalink: /architecture/selected-datatype-catalogue/
nav_order: 22
grapharch:
  subject: urn:inference-engine:docs:selected-datatype-catalogue
---
# ADR 0008: Selected datatype catalogue

## Context

RDF 1.2 Semantics allows every XSD 1.1 datatype in its list, and `rdf:JSON`, in the datatype map of an interpretation. Several
procedures use such a map: comparison of values, refutation, typing of literals, checks for conflicts and proofs of
consistency. They have to agree about what it contains and what its values are.

## Decision

- **One catalog.** `RdfSelectedDatatype` in `rdf-reasoning` lists the datatypes that can be selected. Each of them can be
  selected, in any combination, and constructing a selection cannot fail.
- **One selection.** `LiteralRuleSelection` drives comparison, refutation, typing, class axioms, conflicts and the admission
  of models alike.
- **Selection is explicit.** Encountering a datatype never selects it. The mandatory `xsd:string`, `rdf:langString` and
  `rdf:dirLangString` are always in the map, independently of the selection. An operation that is requested but not supported
  fails before execution.
- **One owner of the semantics.** `rdf-reasoning` owns the clauses, the relations between value spaces and the value identity
  of the catalog. `xsd-datatypes` owns the strict lexical mappings and exact values of XSD. The engine reads and compares, and
  does not reimplement them. A missing or wrong value rule is a defect of those libraries.
- **Shared value spaces.** Comparison uses the value identity of the catalog only. If a datatype derived from `xsd:string` is
  selected, plain `xsd:string` literals take part, because they share one value space.
- **Conflicts.** Every disjoint pair is checked, of two selected datatypes or of a selected and a mandatory one. Datatypes
  that overlap never contradict each other.
- **Inclusions.** A proof of consistency admits a subclass edge between two selected datatypes only if the first value space
  is contained in the second.
- **Lexical errors** carry the error of the shared library.

[ADR 0006](0006-selected-numeric-values.md) decides how values are compared and what a comparison proves.
[ADR 0007](0007-rdf-entailment-regime.md) decides RDF entailment under a selected map, and
[ADR 0022](0022-the-name-owl2-rl.md) the values of `rdf:PlainLiteral`.

## Consequences

- A datatype that the catalog gains is available in every procedure at once.
- Names in the API that start with `Numeric` cover every selected datatype, not only numbers.
- An unselected literal is only equal to the same term, and its lexical form is not checked.

[Design](../design/numeric-values.md#the-catalog) explains how it works.
