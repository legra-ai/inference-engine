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

### Resources denoting literal values

Under a selected map, a non-literal term typed by a mapped datatype denotes a
value of that datatype, and value spaces may be finite (`xsd:boolean`, bounded
integers) or overlap. The procedure therefore builds value models from the
shared catalogue (`rdf-reasoning` ADR 0038): `regions()` partitions the map's
values into regions of equal datatype memberships (the *profile*), each with
an exact capacity.

Additional steps, after step 5:

- Every region gets a `SelectedIntersection` witness typed by its profile, so a
  target blank typed by an intersection such as `byte` ∩ `unsignedByte` matches
  exactly when the intersection is nonempty. Each witness is a sound
  existential consequence of the value spaces alone.
- Every closure resource typed by mapped datatypes `T` is scanned once. A
  mapped datatype IRI typed by a datatype is inconsistent (`DatatypeAsValue`):
  it denotes its datatype, which is not a value. Datatypes sharing no value are
  inconsistent (`EmptyValueIntersection`).
- The resource denotes a value of one of the regions whose profile contains
  `T`. It is therefore typed by every datatype containing all of them (for
  example `byte` ∩ `unsignedByte` entails `short` and `nonNegativeInteger`).
  These typings are staged with `ValueSpaceInclusion` evidence.
- A typed blank occurring only in mapped typings is *isolated*: any value of
  its regions has all its triples, so it needs no value of its own.
- A region is *ample* when its capacity covers every resource that may take a
  value in it plus every distinct named literal value in it. Named values are
  counted per finite region from source and target literals; distinct values
  are retained only where the occurrence count leaves the region tight.
- A resource is *free* when the region whose profile is exactly its entailed
  typing exists and is ample. Every other non-isolated resource is
  *constrained*.

Matching enumerates value assignments of the constrained resources depth-first.
Each resource chooses a new unnamed value in a region within its typing, an
unnamed value already chosen by an earlier resource of that region, or a named
literal value of a tight region; it never chooses beyond the region's capacity.
A choice of an ample region dominates every choice in a region whose profile
contains it, so dominated choices are skipped. For each assignment the target
is matched against the closure plus the profile typings of each assigned value,
with equality given by the assignment: two resources are equal when they share
a value, a resource equals a literal of its named value, and literals compare
by value. The target is entailed exactly when every assignment matches; the
first failing assignment is the countermodel.

### Completeness with literal values

Fix an assignment σ. Its model M_σ interprets free resources as distinct
unnamed values of their minimal regions, constrained resources as chosen,
isolated blanks as any value of their regions, every literal as its value, every
other term as itself, and includes every value of every mapped datatype with
exactly its datatype typings. Ample capacity makes the distinct choices
possible. M_σ satisfies the source: each typing of a resource holds because the
value lies within its typing, and the datatype iff-condition holds by
construction. The matched graph represents M_σ exactly: every element's triples
are those of a closure term identified with it, with its profile typings; an
unnamed value no term denotes is represented by its region witness; and an
isolated blank or witness only adds a subset of an existing element's triples.

Let I be any model of the source. Choose σ by I's equalities among constrained
resources and named values and by each value's region. Since a free value's
profile is the least profile its typing allows, and distinct unnamed values can
be merged, mapping M_σ's values onto I's is a homomorphism preserving names,
literal values and typings; the dominance rule maps a skipped choice to an
enumerated one the same way. So a target matching every M_σ matches every
model, and a failed match in one M_σ is a verified countermodel.

Examples decided by `tests/rdf12_value_models.rs`:

| Source | Target | Result |
| --- | --- | --- |
| `:s :p :a . :a a xsd:boolean . :t :p true, false` | `:t :p _:x . :s :p _:x` | entailed after 2 models |
| same without `:t :p false` | same | not entailed (`:a` = false) |
| `:a`, `:b` typed `yearMonthDuration` and `dayTimeDuration`, `:s :qa :a ; :qb :b` | `:s :qa _:x ; :qb _:x` | entailed (both are PT0S) |
| `:s :p :a . :a a xsd:nonPositiveInteger, xsd:nonNegativeInteger` | `:s :p "-0"^^xsd:integer` | entailed |
| `:a a xsd:byte, xsd:unsignedByte` | `:a a xsd:short, xsd:nonNegativeInteger` | entailed |
| `:s :p :s` | `_:x a xsd:byte, xsd:unsignedByte` | entailed |
| `:s :p :s` | `_:x a xsd:negativeInteger, xsd:nonNegativeInteger` | not entailed |
| `:s :p :a . :a a xsd:integer` (with `negativeInteger`, `nonNegativeInteger`) | `:s :p _:x . _:x a xsd:nonNegativeInteger` | not entailed (2 cases) |
| `xsd:integer a xsd:boolean`, or `xsd:string a xsd:string` | any | inconsistent |

### Limits

`ValueModelLimits` (part of `Rdf12SelectedMap`) bounds retained constrained
resources, retained named values of tight regions, checked models and staged
typings. Exhaustion is a `ValueModels` error, never a verdict. Every graph is
still streamed; retained state is bounded by these limits and the finite
catalogue. No input of the decided RDF fragment is unsupported because of
literal values: `SelectedDatatypeMember` and `SelectedDatatypeVariable` are
removed.

### Use under RDFS

`Rdfs12SchemaEntailment::run_selected` uses the same regions, classification,
assignments and limits. RDF entailment can match every assignment against one
closure, because no RDF rule joins on a resource that an assignment equates. RDFS
rules do: an equated property or class brings its domain, range, subproperty and
subclass declarations. The RDFS procedure therefore closes each case separately
and enumerates again when a case constrains new resources. The procedure and its
argument are in [ordinary schema](../rdfs-schema.md#value-cases).
`tests/schema_value_agreement.rs` compares both procedures on 600 generated
graphs without declarations, where the two regimes coincide.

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
the triple-term and generalized-position restrictions.
`tests/rdf12_value_models.rs` holds W3C-style positive and negative cases for
resources denoting literal values: boolean exhaustion, forced equality in a
one-value region, `byte` ∩ `unsignedByte`, disjoint typings, equality with
named literal values, case splits without a minimal region, datatype IRIs as
values and the model budget. `tests/rdf12_entailment_disk.rs` repeats the
decisions over persisted RocksDB graphs, through reopen and a missing payload,
including boolean exhaustion before and after deleting the second named truth
value.
