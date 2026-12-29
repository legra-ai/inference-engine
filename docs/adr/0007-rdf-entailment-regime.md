---
title: RDF entailment regime
permalink: /architecture/rdf-entailment-regime/
nav_order: 21
grapharch:
  subject: urn:inference-engine:docs:rdf-entailment-regime
---
# ADR 0007: RDF entailment regime

## Context

[RDF entailment](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/#rdf_d_interpretations) is weaker than RDFS entailment. An RDF
interpretation need not satisfy the conditions of RDFS, so `rdfs:Resource` membership or inheritance along subclasses does not
follow. It is more than matching graphs: there are axioms, every predicate is a property, and literals have datatypes. A user
wants a "yes" and a "no" that are both proven.

## Decision

`Rdf12Entailment` decides RDF entailment for RDF graphs without triple terms. The answer is entailed, not entailed,
inconsistent or unsupported.

- **The claim.** Within this scope the procedure is sound and complete, under the mandatory datatype map and under any map of
  [selected datatypes](0008-selected-datatype-catalogue.md). "Entailed" is a proof from sound rules, and "not entailed" is a
  verified countermodel.
- **The scope.** Triple terms, literal subjects and predicates that are not IRIs are unsupported. No input within the scope is
  unsupported because of the values of its literals.
- **Separate from RDFS.** Proofs and countermodels of RDFS are not used for RDF requests.
- **Ill-typed literals.** An ill-typed literal of a mapped datatype makes the source inconsistent, also inside a triple term.
  In the target it has no denotation, so a consistent source does not entail that target.
- **Resources in datatypes.** A resource that is typed by mapped datatypes denotes a value of all of them. If they share no
  value, or if the resource is itself a mapped datatype, the source is inconsistent. If values can run out or a choice of
  values matters, the target must match in every value model.
- **Values.** Under a selected map, literals are compared by value ([ADR 0006](0006-selected-numeric-values.md)).
- **Limits.** Graphs are streamed, and memory is bounded by explicit limits and the finite catalog of datatypes. Exhausting a
  limit is an error, never a negative answer. After any error there is no verdict, and the scratch is discarded.

`rdf-reasoning` owns the clauses and the catalog of value spaces. The engine owns the procedure. The caller owns the scratch
store, which starts with exactly the selected source, and the sink for diagnostics.

## Alternatives

- **Answer RDF requests with the RDFS procedures.** An RDFS proof can use a consequence that RDF does not have, so its "yes"
  can be wrong here.
- **Call typed resources unsupported if their datatypes have few values or overlap.** Such requests can be decided by checking
  the finite number of value models that matter.

## Consequences

- The number of value models can grow fast with the resources that have few possible values. A limit then ends the attempt
  without an answer.
- RDFS cannot reuse the matching of every assignment against one closure, because its rules join on resources that an
  assignment equates. [ADR 0006](0006-selected-numeric-values.md#schema-decisions) decides those requests.

[Design](../design/rdf-entailment.md) explains how it works, with the completeness argument for the
[mandatory map](../design/rdf-entailment.md#completeness) and for
[selected maps](../design/rdf-entailment.md#completeness-with-literal-values).
