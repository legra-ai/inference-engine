---
title: RDF entailment regime
permalink: /architecture/rdf-entailment-regime/
nav_order: 21
grapharch:
  subject: urn:inference-engine:docs:rdf-entailment-regime
---
# ADR 0007: RDF entailment regime

Status: Accepted

## Decision

`Rdf12Entailment` decides
[RDF 1.2 RDF entailment](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/#rdf_d_interpretations)
for RDF graphs without triple terms under the mandatory datatype map:
`xsd:string`, `rdf:langString` and `rdf:dirLangString`. It returns entailed,
not entailed, inconsistent or unsupported. Triple terms, literal subjects and
non-IRI predicates are unsupported. Budget exhaustion is an error, never a
negative answer.

RDFS proofs and RDFS countermodels are not used for RDF requests. RDF
interpretations need not satisfy RDFS conditions, so RDFS consequences such as
`rdfs:Resource` membership or subclass inheritance are not RDF entailments.

`rdf-reasoning` owns the clauses: the RDF axiom family, the RDF container axiom,
`rdfD1a`, GrdfD1, `rdfD2` and the three pairwise default-datatype conflicts.
The engine adds an RDF-only seeding call that stages the container's RDF axiom
without its RDFS axioms, and an occurrence typer that runs `rdfD2` without
`rdfs4`.

## Procedure

1. Admit both graphs in one bounded occurrence traversal each. While admitting,
   seed the RDF axiom `rdf:_n rdf:type rdf:Property` of every container IRI
   appearing in the source or target.
2. Stream every source literal through the shared validator. An ill-typed
   recognized literal makes the source inconsistent.
3. Seed the finite RDF axioms, `rdf:_1` and one `rdfD1a` blank witness per
   default datatype.
4. Apply GrdfD1 to every source literal and `rdfD2` to every source predicate.
   Each conclusion is an `rdf:type` triple with a non-literal object, and
   `rdf:type` is already a typed property. A second pass therefore adds nothing.
5. A member typed by two of the pairwise disjoint default datatypes makes the
   source inconsistent.
6. An ill-typed recognized target literal has no denotation. No interpretation
   satisfies such a target, so the consistent source does not entail it.
7. Otherwise run the consistent simple matcher of the target against the
   closure.

## Completeness

Let C be the closure from step 4. If the matcher finds no instance, the
following interpretation satisfies the source and falsifies the target:

- Every IRI, blank node and literal of C denotes itself, with two exceptions. A
  valid recognized literal denotes its prescribed value. A non-literal term typed
  by a default datatype in C denotes a fresh value of that datatype. Every
  default value space is infinite, so fresh values exist. Step 5 guarantees at
  most one default datatype per term.
- IEXT is C, read through these denotations. IP is the set of `rdf:Property`
  members in C.
- Every value of a default datatype that no term denotes is typed only by its
  datatype.

`rdfD2` puts every predicate in IP, so IP is exactly the set of
`rdf:Property` members. The RDF axioms hold for the seeded container IRIs.
Every other `rdf:_n` behaves the same as `rdf:_1`, because no other triple
mentions it. For each default datatype, GrdfD1 and the fresh values give the
iff-condition between datatype membership and the value space. Language-tag
identity is case-insensitive, so equal values are equal terms.

A target triple holds in this interpretation only when C contains an instance
of it. An unnamed value occurs in exactly one triple, its datatype typing. The
`rdfD1a` witness of the same datatype also matches that triple. A failed match
is therefore a verified countermodel, and a found match is a proof from sound
rules.

## Selected datatype maps

`Rdf12Entailment::with_selected` extends the map with any `Rdf12SelectedMap`
of the [catalogued datatypes](0008-selected-datatype-catalogue.md),
including `rdf:JSON`. The procedure changes as follows:

- Before admission, every source literal, nested triple-term literals included,
  is read through EOF. An ill-typed default or selected literal makes the source
  inconsistent, because RDF 1.2 gives every literal occurrence a denotation.
- Step 3 also seeds one `rdfD1a` witness (`SelectedRdfD1a`) per selected
  datatype.
- Step 4 also applies the datatype iff-condition to source literals: a literal
  is typed by every selected datatype, and by `xsd:string`, whose value space
  contains its value (`"01"^^xsd:byte` is an `xsd:integer`; an `xsd:token` is an
  `xsd:string`).
- Step 5 also checks every disjoint pair of selected and mapped datatypes.
- Step 6 also treats an ill-typed selected target literal as unsatisfiable.
- Step 7 compares recognized literals by value identity.

The countermodel above uses a fresh value for a non-literal typed by a
datatype, and a single typing for unnamed values. Selected value spaces may be
finite (`xsd:boolean`, bounded integers) or overlap, so a typed resource may be
forced to equal a named value or to be in several datatypes, and a target blank
typed by a selected datatype may need a value in an intersection. Those inputs
are `SelectedDatatypeMember` (source resource typed by a selected datatype,
after the contradiction check) and `SelectedDatatypeVariable` (target blank typed by a
selected datatype). Elsewhere, every literal in C has exactly its value's
typings, each unnamed value occurs only in typing triples, and the
`rdfD1a` witness of each datatype matches a single typing, so the
argument above still applies.

Measured on the pinned RDF 1.2 semantics suite: all 8 RDF-regime cases that
request extra datatypes (7 `rdf:JSON`, and `malformed-literal` with
`xsd:integer`) pass, and the simple-regime `opaque-literal` case passes
through `NumericProofSearch`, which compares literals inside triple terms.

## Resources and failures

Graphs are streamed through scans. Retained state is the traversal stack, one
literal buffer, one target diagnostic and the matcher's capped bindings. Closure
facts go to the caller's spilled scratch store, which initially holds exactly
the selected source. Source diagnostics go to the caller's sink. On any error
the scratch is discarded and no verdict is reported.

## Evidence

The inherited W3C matrix now decides `rdf-charmod-uris-test003/004` and
`statement-entailment-test002/004`. `tests/rdf12_entailment.rs` covers
reification, literal objects, axioms, container and witness entailment, typed
blanks, RDFS-only consequences, both inconsistency forms, ill-typed targets and
both unsupported forms. `tests/rdf12_entailment_disk.rs` repeats the decisions
over persisted RocksDB graphs, through reopen and a missing payload.
