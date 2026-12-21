---
title: RDFS closure
permalink: /architecture/rdfs-closure/
nav_order: 23
grapharch:
  subject: urn:inference-engine:docs:rdfs-closure
---
# ADR 0009: RDFS closure

Status: Accepted

## Context

`rdfs-core` runs the fourteen structural rules of RDFS. The axioms, datatype
semantics and container vocabulary were added only inside the entailment
procedures, so plain materialization did not give an RDFS closure.

RDF 1.2 Semantics, Appendix A, describes a closure for finite graphs. Its
completeness is stated there as a conjecture. The closure over all `rdf:_n` is
infinite, and `rdfs14` adds typings for every triple term in the data.

## Decision

`Rdfs12Closure` materializes a finite RDFS closure of one graph. The command-line
profile and the shared `rdf-reasoning` preset are both named `rdfs`.

### A new profile

`rdfs-core` is unchanged. The ordinary-schema, source and context procedures run
it over stores in which they place the axioms and typings themselves, and it is a
documented selection of fourteen rules. Adding axioms to it would duplicate their
work and change results for its users.

`ExecutionProfile` does not accept `rdfs`: a `Reasoner` runs only rules, and this
closure also reads literal values. `compile_profile("rdfs")` returns the
structural program: 53 axioms, the 4 axioms of `rdf:_1` and the 14 rules. Its
exclusions list what a rule program alone cannot express.

### Contents

1. All source literals are inspected. An ill-typed literal of a mapped datatype
   makes the graph inconsistent before anything is written.
2. The store receives the RDF, RDFS and mandatory datatype axioms; the
   declaration of each selected datatype; the axioms of `rdf:_1` and of each
   container property in the graph, inside triple terms too; and blank
   witnesses. There is one witness for each nonempty class the standard requires,
   for each selected datatype, and for each further combination of mapped
   datatypes that has values of its own.
3. Each literal is typed by every mapped datatype that contains its value. Every
   appearing term is typed as a resource and every predicate as a property,
   terms inside triple terms included.
4. The fourteen rules and value-space inclusion between datatypes run to their
   common fixpoint.
5. The closure is inconsistent if a resource is in mapped datatypes without a
   common value, a mapped datatype is typed as one of its own values, a literal is
   typed by a mapped datatype that lacks its value, or a mapped datatype is a
   subclass of another whose values do not include its own.

Rules only rearrange terms that already occur, so every step is finite.

An inconsistent graph is reported with a witness, and the partial closure must be
discarded. Everything follows from an inconsistent graph, so none of its
consequences is useful. An exhausted budget is an error, never a completed
closure.

### Datatype map

The map holds `xsd:string`, `rdf:langString`, `rdf:dirLangString` and the
[selected datatypes](0008-selected-datatype-catalogue.md). Encountering a
datatype does not select it. A literal of an unselected datatype is an ordinary
resource whose lexical form is not checked.

### Generalized triples

A tuple whose subject is a literal or a triple term is not an RDF triple, but
rules can need it as a premise: the range of a property can type a literal, and
its class can have superclasses. The store therefore keeps such tuples. The
command line omits them from its RDF output and counts them, as for `rdfs-core`.
A source must be an RDF graph. A source that already types a literal by a
mapped datatype is rejected with `GeneralizedSource`.

### `rdfs14` on demand

Every triple term is an `rdfs:Proposition`. These typings, and the ones that follow
from a superclass of `rdfs:Proposition`, grow with the data and are determined by
the triple term alone. The closure does not store them.
`Rdfs12PropositionView` is a `TripleSource` over the closure that derives them
while it is scanned.

The view uses the closure's own blank proposition, the `rdfs14a` witness. That
blank occurs only in its typing as `rdfs:Proposition` and in what follows from it.
A rule that applies to it applies equally to each triple term, so each of its rows
holds for each triple term. With a bound subject the view needs one metadata read,
one probe for the triple term and one scan of the witness's rows. With an unbound
subject it streams the stored resources.

The command prints that these typings are absent. They have a triple term as
subject, so RDF output could not contain them in any case.

One case is outside the view. A graph can make every proposition a datatype, a
container membership property or a value of a mapped datatype, for example with
`rdfs:Proposition rdfs:subClassOf rdfs:Datatype`. Each triple term then has
consequences of its own that the witness does not show. The report has
`PropositionTypings::Partial` for such a graph.

### Storage and memory

Each tuple is written as soon as it is derived, and the next one is derived only
after that write completes. Reads are streamed from snapshots. Memory holds the
finite datatype catalogue, the open cursors, and one term and its bounded nesting.
No structure grows with the graph.

## Completeness

**Soundness.** Every axiom and witness is true in each RDFS interpretation that
recognizes the map, with each blank read existentially. Literal typings follow
from the datatype value spaces. Each rule and value-space inclusion preserves
truth. An inconsistency is reported only for one of the conditions in step 5,
none of which an interpretation can satisfy.

**Completeness.** Let a target use only IRIs and literals that occur in the
closure, or blanks. The graph entails the target exactly when the target matches
the closure, read through the proposition view, under these conditions:

- The report's `confined` count is zero.
- The report's `propositions` is `Complete`, when the match needs a typing of a
  triple term.
- Literals of mapped datatypes are matched by value, so that `"1"` matches
  `"01"` for `xsd:integer`.
- No literal is used as a class or a property. The rules join on terms, so they do
  not connect two spellings of one value.

The argument takes the closure as an interpretation: resources are the closure's
terms with equal literal values identified, and extensions are read from its
rows. Each condition of RDFS is either a rule or a check of step 5. A blank in a
mapped datatype needs a value other than every named one, which exists when its
datatypes leave an unbounded set of values.

`confined` counts the resources for which that fails: their datatypes leave a
finite set of values, as with `xsd:byte` or `xsd:boolean`, or a set whose parts
belong to different datatypes. Such a resource can be forced to equal another
one. The closure omits consequences, and possibly an inconsistency, that only
checking each value shows. `Rdfs12SchemaEntailment::run_selected` checks those
cases for a given target, as
[ADR 0007](0007-rdf-entailment-regime.md) describes.

The standard leaves the completeness of its closure as a conjecture. This is
therefore an argument supported by tests, not a proof.

**New names.** A target can use a name that the closure does not contain. The
graph entails some triples about it, such as `rdf:_7 rdf:type rdf:Property` or
that any IRI is an `rdfs:Resource`. No finite closure contains all of these. Add
the name to the graph's vocabulary, or use an entailment procedure, which adds
the target's names itself.

## Evidence

- All 35 inherited W3C entailment entries to which a closure applies agree with
  matching against it: every RDFS entry, and each positive entry of a weaker
  regime. The RDF 1.2 RDFS entries are also checked against the closure.
- `tests/rdfs_closure_agreement.rs` compares 240 generated graphs with the
  saturated `Rdfs12Source` construction: 209 closures are equal, 24 hold the
  stored part with `Partial` propositions, and 7 are inconsistent.
- The same file compares 400 generated questions with
  `Rdfs12SchemaEntailment::run_selected`: 74 entailed, 235 not entailed and 15
  inconsistent, all in agreement. The other 76 are outside that procedure.
- `tests/rdfs_closure_disk.rs` closes a persisted graph, reopens the database and
  reads the closure and its proposition typings back.

One release-build run of the command on an Apple silicon Mac, over 30,049 triples
with 10,000 distinct integers, wrote 88,099 triples with `--profile rdfs` and two
selected datatypes in 115 s, at a peak of 110 MiB. `rdfs-core` took 52 s and
108 MiB for the same file. Other builds were running on the machine, so the
times are only indicative.

## Consequences

- `Rdf12SourceDiagnostic` has two new variants, `LiteralOutsideDatatype` and
  `FalseDatatypeInclusion`. An exhaustive match on it must handle them.
- The closure of an empty graph holds 180 triples. `--emit inferred` output
  includes them for every graph.
