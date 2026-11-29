# Checked ground decisions over ordinary vocabulary

`entailment::SchemaFreeGroundEntailment` returns complete positive and negative
RDFS 1.2 decisions within a checked fragment. Both selected graphs are literal-free
normative RDF; every appearing IRI lies outside the RDF, RDFS and XSD namespaces;
the target is ground, recursively including triple terms. Source blanks are
permitted. Full RDFS decision support remains in development.

Admission streams the complete original source and then the complete target.
An excluded occurrence returns `Unsupported` with its term, original root,
source/target role and recursive path. A storage, metadata, cancellation or budget
failure returns an error. Neither is `NotEntailed`. The full `rdfs` execution
selector remains unavailable.

## Why an absent ground triple has a countermodel

This construction applies the conditions in
[RDF 1.2 Semantics §§5, 7, 8 and 9](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/).
It recognizes exactly the three mandatory default datatypes. It does not depend
on a finite constructor schedule or an unproved saturation cutoff.

Start with their fixed datatype denotations and literal values. Assign fresh,
distinct atoms to all other IRI names and to every source blank. Keep these atoms
separate from fixed datatype objects, literal values and constructor outputs.
Close this base under fresh tagged finite ternary trees. This universe `IR` has
an injective total constructor `IT(x,p,y)` on `IR³`. Choose `IP = IC = IR`, so every
resource can act as a property and a class. Interpret each triple term recursively
using `IT`; do not fold or identify different constructor outputs.

Choose class extensions as follows:

| Class | Extension |
| --- | --- |
| Resource, Class, Property, and all otherwise unrestricted classes | IR |
| Literal | Defined literal values LV |
| Each recognized default datatype | Its specified value space |
| Datatype | The three recognized datatype denotations |
| ContainerMembershipProperty | Canonical positive `rdf:_n` denotations |
| Proposition | The image of IT |

Define `rdf:type` from these extensions. Choose `rdfs:subClassOf` as the transitive
closure of identity, every class-to-Resource pair, the stipulated subclass axioms
and each recognized datatype-to-Literal pair. These pairs preserve class-extension
inclusion: the exceptional sets lie in IR, and datatype values lie in LV.

Choose `rdfs:subPropertyOf` as identity together with `_n → member` and
`isDefinedBy → seeAlso`. Distinct reserved names prevent these nonidentity edges
from composing with one another, so the relation is already transitive. Its
nonidentity endpoint properties have empty binary extensions. No such edge
enters an ordinary predicate.

Set domain and range extensions to the stipulated axioms. Their nonempty reserved
relations satisfy universal Resource/Class/Property endpoint conditions. The
narrow Literal ranges of label/comment and Proposition range of reifies are
vacuous because those properties are empty. Subject/predicate/object and
first/rest are empty too. Container properties are in IP, their class and
Resource domain/range conditions hold, and nil belongs to List. The induced type
relation gives the required exact Property and datatype memberships. The default
value spaces and constructor image provide the required nonempty classes.

Every remaining reserved property is empty. Give each ordinary predicate exactly
its asserted source endpoint pairs under the fresh source assignment. Class and
binary property extensions are independent: choosing `ICEXT(c) = IR` does not
make `IEXT(c)` universal. No source schema or incoming nonidentity subproperty
edge requires additional ordinary pairs.

This is an RDFS interpretation satisfying the source. Fresh source blank atoms
cannot accidentally equal target names, and injective free constructors cannot
make distinct nested ground terms equal. A ground target triple absent from the
source is therefore false in this interpretation. A source instance of the whole
ground target proves entailment by simple entailment. The shared matcher can
thus decide both directions after admission. The symbolic model need not be
materialized or enumerated.

The construction gives no decision for schema-bearing graphs, literals, target
existentials or generalized positions. Those restrictions are essential to this
proof. No broader consistency or negative-completeness claim follows.

## Storage and resource contract

Implement `TripleSource`, `EntailmentTerms` and `IriTermAccess` over immutable
selected graphs and a shared exact identity domain. IRI access may borrow or share
metadata; cap owned bytes before allocation. Unknown keys and unsupported term
extensions fail, and metadata must already describe syntax-validated RDF terms.
Source and target identities preserve scoped blanks and canonical recursive term
equality. The operation performs no writes, dictionary growth or closure build.

A source handle represents the explicitly selected logical graph. Preserve its
snapshot and graph provenance with the result; an unrelated named graph is not
an implicit assumption. Keep the graph/dictionary immutable across admission and
matching scans. Use the original selected snapshot: an augmented RDFS scratch
graph normally contains standard vocabulary outside this fragment.

`SchemaFreeGroundLimits` supplies admission depth/occurrence/work caps, matching
caps and a per-IRI byte cap. Admission reuses the traversal's triple-term
classification. IRI reads and blank checks each occur at most once per relevant
appearance; the shared matcher retains only its explicitly capped target state.
No graph or dictionary is collected. Late failures and exhausted limits remain
errors even when useful rows were already inspected.

## Measured authored evidence

The revision-3 harness invokes the checked fragment uniformly on original source
snapshots. Unsupported scope continues to the existing positive-proof phases;
actual errors abort that case. Expected verdicts only grade observed results.
The twenty authored cases now have thirteen positive proofs, one negative
countermodel decision (`rdf12-quoted-content-not-asserted`), six unsupported
cases, zero failures and zero execution errors. These are separate from official
W3C conformance. The remaining six general negative cases still require further
justified decision procedures.

## Disk-backed acceptance

Run the native storage test with:

```sh
cargo test --locked --features oxigraph-disk-tests --test schema_free_ground_disk
```

It uses Oxigraph's RocksDB store and requires a C++ toolchain and libclang.
Linux CI installs those prerequisites and runs this test before the aggregate
publication gate. The storage feature is opt-in for tests; language binding
artifacts keep their normal feature set.

The fixture persists data, closes the writer and reopens read-only for each
check. An unselected named graph contains both the queried assertion and an RDFS
domain statement. Neither changes the selected source's decision. Adding the
assertion to the selected source changes the result to entailed; deleting it and
reopening restores the negative decision. The asserted quote remains entailed.
The database's quad count also proves the checker added no facts.

All native open/write/flush/close operations, snapshot construction and one-quad
reads use explicit blocking-task boundaries. The selected input remains immutable
through admission and matching. The fixture adapter has exactly seven declared
terms and at most six quads; production Oxigraph adapter qualification remains a
separate task. It neither hydrates an arbitrary graph/dictionary nor substitutes
an in-memory store when a disk operation fails.
