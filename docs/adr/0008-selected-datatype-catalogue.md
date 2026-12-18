---
title: Selected datatype catalogue
permalink: /architecture/selected-datatype-catalogue/
nav_order: 22
grapharch:
  subject: urn:inference-engine:docs:selected-datatype-catalogue
---
# ADR 0008: Selected datatype catalogue

Status: Accepted

## Context

ADR 0006 selected integer, decimal, float, double, int and XMLLiteral through
separate numeric and XMLLiteral types. RDF 1.2 Semantics allows every XSD 1.1
datatype in its list, plus `rdf:JSON`, in a D-entailment datatype map.
`rdf-reasoning` 2.23.16 (ADR 0038 there) catalogues them as one
`RdfSelectedDatatype`, with exact value identity (`RdfSelectedValue`), value-space
relations and one conflict identifier per disjoint pair.

## Decision

`LiteralRuleSelection` is a fixed-size set over the 40 catalogued datatypes. The
same selection drives value comparison (`NumericProofSearch`), checked refutation
(`check_numeric`), `GrdfD1` typing, shared class axioms, disjoint-pair conflicts
and model admission. Encountering a datatype never selects it.

- Construction cannot fail; there is no per-datatype refusal.
- Comparison uses `RdfSelectedValue` identity only. When a string-derived type is
  selected, plain `xsd:string` literals take part in comparison, because they
  share one value space.
- Model admission accepts a subclass edge between two selected datatypes only
  when the first value space is contained in the second.
- Conflict clauses come from `RdfSelectedDatatypeConflictId::selected`, so every
  disjoint pair (selected/selected and selected/mandatory) is checked; overlapping
  pairs are never contradictions.
- Lexical errors are reported as `NumericLiteralDiagnostic::SelectedLexical`
  carrying the shared `RdfSelectedValueError`.

Semantics are not reimplemented here. A missing or wrong value rule is a defect
of `xsd-datatypes` or `rdf-reasoning`.

## Consequences

Measured with `cargo test` and `cargo test --features oxigraph-disk-tests`
(467 tests pass): every family proves equal values and refutes distinct ones in
memory and through a persisted reopen; the inherited W3C RDF 1.1 matrix stays at
48 of 48. The `Numeric*` type names are historical and now cover every selected
datatype. Accepting selected maps in the RDF regime (ADR 0007) is a separate
decision.
