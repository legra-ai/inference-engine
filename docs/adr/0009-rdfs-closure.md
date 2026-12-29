---
title: RDFS closure
permalink: /architecture/rdfs-closure/
nav_order: 23
grapharch:
  subject: urn:inference-engine:docs:rdfs-closure
---
# ADR 0009: RDFS closure

## Context

The fourteen structural rules of `rdfs-core` are only a part of RDFS. An RDFS closure also has axioms, the semantics of
datatypes and the vocabulary of containers. Appendix A of
[RDF 1.2 Semantics](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/) describes a closure for finite graphs and states its
completeness as a conjecture. The closure for all `rdf:_n` is infinite, and `rdfs14` adds typings for every triple term in the
data.

## Decision

`Rdfs12Closure` materializes a finite RDFS closure of one graph. The profile of the command and the preset of `rdf-reasoning`
are both named `rdfs`.

- **Contents.** The closure has the axioms of RDF, RDFS and the mapped datatypes, the axioms of `rdf:_1` and of the container
  properties in the graph, blank witnesses for classes that must have a member, the typings of literals and terms, and
  everything that the fourteen rules and the inclusion of value spaces derive from these.
- **Datatypes.** The map has the mandatory datatypes and the [selected ones](0008-selected-datatype-catalogue.md). A literal of
  another datatype is an ordinary resource, and its lexical form is not checked.
- **Soundness and completeness.** Everything in the closure follows from the graph. A target whose IRIs and literals all occur
  in the closure follows exactly when it matches the closure, read through the view of triple terms, if:
  - no resource is confined to a finite or divided set of values,
  - the typings of triple terms are complete, when the match needs one,
  - literals of mapped datatypes are matched by value,
  - no literal is used as a class or property.

  This is an [argument supported by tests](../design/rdfs-closure.md#completeness), not a proof.
- **What is missing is reported.** The report counts the confined resources, and says if the typings of triple terms are
  partial. The closure does not check values case by case.
- **Inconsistency.** An inconsistent graph is reported with a witness, and the partial closure must be discarded.
  [ADR 0012](0012-datatype-errors.md) decides the separate tolerant closure, which the command uses.
- **Limits.** An exhausted budget is an error, never a completed closure. No structure in memory grows with the graph.
- **Generalized triples.** Tuples with a literal or triple term as subject stay in the store, because rules can need them. The
  command leaves them out of its RDF output and counts them. The source itself must be an RDF graph.
- **Triple terms.** That each triple term is an `rdfs:Proposition` is not stored. `Rdfs12PropositionView` derives it during a
  scan, and the command says that these typings are absent.
- **Rules alone.** `rdfs-core` stays a selection of fourteen rules without axioms. A `Reasoner` runs only rules, so
  `ExecutionProfile` does not accept `rdfs`.

## Alternatives

- **Add the axioms to `rdfs-core`.** The ordinary-schema, source and context procedures run it over stores in which they place
  axioms and typings themselves. This would duplicate their work and change results for its users.
- **Give the consequences of an inconsistent graph.** Everything follows from it, so none of them is useful.
- **Store the typings of triple terms.** They grow with the data and are determined by the triple term alone.

## Consequences

- A target can use a name that is not in the closure, such as `rdf:_7`. No finite closure has all true statements about such
  names. The user adds the name to the graph or uses an entailment procedure.
- The closure of an empty graph is not empty. [ADR 0014](0014-command-line-defaults.md) decides what the command shows of it.

[Design](../design/rdfs-closure.md) explains how it works.
