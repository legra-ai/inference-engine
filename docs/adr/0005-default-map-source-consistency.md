---
title: Default-map source consistency
permalink: /architecture/default-map-source-consistency/
nav_order: 19
grapharch:
  subject: urn:inference-engine:docs:default-map-source-consistency
---
# ADR 0005: Default-map source consistency

Status: Accepted

## Decision

The ordinary-schema consistency controller establishes the existence of an
[RDF 1.2 RDFS interpretation](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/)
by complete source admission and streamed literal inspection. Its datatype map
contains the mandatory `xsd:string`, `rdf:langString` and `rdf:dirLangString`
datatypes. Additional recognized datatypes require an explicit map and procedure.

The [ordinary-schema model](../rdfs-schema.md) admits literals in normative object
positions, including objects inside triple terms. Literal predicates and literal
subjects are generalized positions and are excluded. Root schema admission uses
the same checked ordinary-name boundaries as structural decisions. Literal datatype
metadata does not assert a triple, declare a datatype, or enlarge the selected map.

`rdf-reasoning` owns the recognized datatype and lexical semantics; shared XSD
helpers supply the underlying character/value rules. The engine reuses
`Rdf12LiteralValidator` and caller-owned `LiteralReader` handles. It does not
implement another datatype parser or normalize asserted RDF term identities.

## Model obligation

Prescribed values interpret valid recognized literals. Each distinct opaque
literal can denote a fresh literal-value atom outside the three prescribed value
spaces. Equal opaque literals share an atom. Invalid lexical forms for an
unrecognized datatype impose no recognized-datatype constraint.

These values extend the ordinary-schema model's resource domain and literal-value
set. Ordinary class extensions contain the resource domain. Ordinary property
extensions contain the asserted pairs propagated along admitted subproperty paths,
with literal denotations substituted for object terms. The fixed default datatype
class extensions retain their prescribed value spaces. Free triple-term
construction is defined over the extended domain. Asserted schema pairs are
included in their relations; extension inclusion alone does not assert a pair.
The admitted root grammar excludes schema paths imposing additional restrictions
on fixed datatype classes. This supplies a model of every completely admitted
source whose recognized literals are well-typed.

A recognized ill-typed appearing literal has no prescribed denotation and prevents
an interpretation of its source, including when it appears inside a triple term.
The controller retains the first complete lexical diagnostic as its witness.

Literal value identification can collapse distinct RDF terms. Model existence
therefore supplies no justification for syntactic negative-entailment tests on
literal-bearing graphs. Target matching and countermodel procedures retain their
independent literal-free admission conditions.

## Execution and failure contract

One bounded recursive occurrence cursor reads the immutable selected graph. Literal
inspection opens exactly the authoritative appearing key and consumes its payload
through EOF before continuing. No graph, dictionary or whole lexical form is
collected. The controller retains its bounded traversal stack, the validator's
fixed buffer, counters and one diagnostic.

Traversal and metadata limits bound structural work. One aggregate lexical-byte
budget includes recognized and opaque literal appearances, including repetitions.
A zero-byte budget permits empty lexical forms only after successful EOF probes.
Caller adapters enforce their dictionary, metadata, storage and I/O bounds.

Both consistency and inconsistency results require complete admitted source EOF
and final cancellation checks. Later cursor, reader, metadata, UTF-8, cancellation
or budget failures invalidate pending semantic observations. A missing reader for
an admitted literal is an access-contract error. Unsupported source schema gives
no consistency verdict. Source, dictionary and payload snapshots retain the same
meaning throughout; callers retain their graph/snapshot and implementation identity.
Serialized counters and diagnostics are observations, not independently verified
proofs. The controller does not run a rule closure, allocate scratch, or publish RDF.
