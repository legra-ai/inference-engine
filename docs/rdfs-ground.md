---
title: Does one graph follow from another?
permalink: /rdfs-ground/
parent: Rust library
nav_order: 4
grapharch:
  subject: urn:inference-engine:docs:rdfs-ground
---
# Does one graph follow from another?

`entailment::Rdfs12FragmentEntailment` answers this question for simple graphs. Here the *source* is your data, and the
*target* is the graph you ask about. What makes it special is that it can say **no**, and mean it.

That is harder than it sounds. If you look for a proof and find none, there can still be one that you missed. To say no,
you have to show a world in which everything in the source is true and the target is not. This page says when the engine
can do that.

If your data has subclasses, subproperties, domains or ranges, use the version for
[graphs with a schema](rdfs-schema.md).

## The answers

| Answer | Meaning |
| --- | --- |
| `Entailed` | The target follows. |
| `NotEntailed` | The target does not follow. `refutation` says why, and for most reasons which triple is the cause. |
| `Unsupported` | The engine cannot answer this question. You get the triple that it cannot handle. |
| An error | A read failed, a limit was reached or the call was cancelled. |

Only the first two tell you something about the graphs.

## Which graphs it can handle

Neither graph can have literals. For those, see [Values of datatypes](numeric-datatypes.md#say-that-a-graph-does-not-follow).
Blank nodes and triple terms are fine.

A triple in the source can have a property of your own, so one that is not from RDF, RDFS or XSD. Only three other kinds of
triples are allowed there:

- `p rdf:type rdf:Property`, for a property `p` of your own
- `rdfs:Resource rdfs:subClassOf rdfs:Class`
- `rdfs:Proposition rdfs:subClassOf rdf:Property`

Names from RDF and RDFS can be the subject or object of a triple, and can be used inside triple terms. A triple inside a
triple term is not stated as a fact, so it does not count as a schema.

The target can have any property. If all its properties are your own, you always get yes or no. If it also has triples such as
`x rdf:type C`, the engine can only say no, or `Unsupported`. It says no in these cases:

| Reason (`refutation`) | When |
| --- | --- |
| `OrdinaryProjection` | The triples with your own properties do not match the source. |
| `DefaultDatatypeMembership` | The target says that one of your names is an `xsd:string`, `rdf:langString` or `rdf:dirLangString`. |
| `NamedPropertyMembership` | The target says that one of your names is a property, and the source neither uses it as one nor says that it is one. |
| `TripleTermPredicate` | A triple term in the target has a middle part that the source neither uses as a property nor calls one. |

Using a name as the middle part of a triple term counts as using it as a property. Using it as a subject or object does not.

## What you implement

`TripleSource`, `EntailmentTerms` and `IriTermAccess`, for both graphs, with the same keys for terms.

- Use your original data, and not a graph with facts that were added by rules. That usually has RDFS triples that are not
  allowed here.
- The graphs must not change during the call. The engine never writes to them, and it does not load them into memory.
- If you cannot read a term, return an error.
- Keep the answer together with the version of the data that it is about.

`Rdfs12FragmentLimits` limits the depth of triple terms, the number of terms, the work, and the size of an IRI. The checks for
properties read the source once for each name in question, so they take the most work. Both graphs are always read to the end,
also when the answer is already known, so that an error is not missed.

## How it is tested

The [24 cases from `rdf-reasoning`](conformance.md#our-own-tests) use this procedure first. There is also a test with a real
database on disk. It checks that adding a fact changes the answer, that removing it brings the old answer back, that other
named graphs have no influence, and that nothing is written:

```sh
cargo test --locked --features oxigraph-disk-tests --test schema_free_ground_disk
```

It needs a C++ compiler and libclang.

## Why a "no" is correct

This part is the mathematical proof. You do not need it to use the library.

It builds an interpretation, in the sense of
[RDF 1.2 Semantics, sections 5, 7, 8 and 9](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/), in which the source is
true and the target is false. *Ordinary* names are those that are not from RDF, RDFS or XSD. The only datatypes are the three
mandatory ones. The engine never builds this interpretation: it only has to exist.

### The interpretation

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
closure of identity, every class-to-Resource pair, the stipulated subclass axioms, the admitted source subclass pairs
(Resource-to-Class and/or Proposition-to-Property), and each recognized
datatype-to-Literal pair. These pairs preserve class-extension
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
make `IEXT(c)` universal. The three admitted schema forms hold in this completion: every named resource
is a property, every resource is a class, and the constructor image is a subset
of the property set. No incoming nonidentity subproperty edge requires additional
ordinary pairs.

This is an RDFS interpretation satisfying the source. Fresh source blank atoms
cannot accidentally equal any target name, including fixed standard names and
datatype objects. Injective free constructors keep distinct nested source terms
separate. The symbolic model need not be materialized or enumerated.

### The triples with your own properties

Let `P` retain exactly the target roots with ordinary fixed predicates, preserving
all term identities, recursive structure and shared target blank scopes. It is a
conjunction of constraints from the original target, without asserting any quoted
contents. Ordinary property extensions in the constructed model are exactly the
assigned source endpoint pairs.

If a model assignment satisfied `P`, each root would equal a source pair. Fresh
atoms and injective recursive constructors let each occurring target blank's
denotation be represented by a source appearing term. One assignment across the
whole projection yields one consistent syntactic substitution across all its
patterns, including nested and outer appearances of the same blank. Different
target blanks may choose the same source representative. Distinct fixed names
cannot replace one another or a fresh source blank atom.

Complete failure of consistent simple matching therefore falsifies `P` in this
source model, and so falsifies the full target. Matching
success proves the full target only when no roots were discarded; ordinary
simple entailment then supplies the positive proof. Success with a standard
tail is inconclusive: this controller does not evaluate that tail.

### Names and datatypes

In the same completion, each ordinary named atom is separate from all three
fixed default datatype value spaces. A ground target conjunct
`u rdf:type D`, where `u` is an ordinary IRI and `D` is a shared mandatory default
datatype, is therefore false in this source model. Other existential conjuncts
cannot repair that false ground conjunct. The subject may occur as a source
subject, predicate or object, or may be absent from the source.

This is one chosen countermodel. It does not assert that ordinary IRIs can never
denote literal values, and it adds no unique-name rule. A blank subject cannot
receive this certificate: the nonempty value spaces provide existential
witnesses. Unrecognized datatype classes and memberships appearing only inside
quoted terms are also outside this certificate.

### Names that are not properties

For the same admitted source, let `B` contain all required standard property
denotations, including every canonical `rdf:_n`, plus all named predicates
appearing in source roots or nested triple terms, plus the subjects of asserted
named-property declarations. Retain separate fresh atoms for
other names and source blanks. Generate finite constructor trees whose middle branches are properties. If the
source asserts Proposition-to-Property, constructor outputs are also properties;
otherwise only `B` are properties. This is a mutual finite-tree construction:
an atom is a property exactly when in `B`, while a constructor node is a property
exactly when that flag is present. It defines `IR` and `IP` without folding trees,
and gives an injective total `IT` on `IR × IP × IR`.
Choose `IC = IR` and `ICEXT(Property) = IP`. Keep the other class sets
from the first completion, with Proposition now the image of this constructor.

Include the admitted source subclass pairs in the generators of the transitive
subclass relation here too. Resource-to-Class preserves `IR ⊆ IR`;
Proposition-to-Property preserves `image(IT) ⊆ IP` by the constructor-property
choice above. These pairs must actually belong to the subclass relation:
class-extension inclusion alone does not assert a subclass triple.

Source triple terms are defined because each of their predicates belongs to `B`.
The standard subproperty relation has identity only on `IP`, plus the same
container and isDefinedBy edges. All endpoints are in `IP`, and the nonidentity
binary extensions are empty. Its domain/range constraints therefore hold.
ContainerMembershipProperty remains a subset of Property; Property is a subset
of Resource. The remaining standard conditions and exact ordinary source pairs
continue to hold. This is a source model without making every resource a property.

An ordinary named `q` absent from all source predicate occurrences and root
property declarations is outside `IP` in this completion. Consequently the fixed target conjunct
`q rdf:type rdf:Property` is false. Merely using `q` as a source subject/object
does not invalidate this certificate, while using it as a predicate inside an
unasserted quoted triple does. This does not assert the quoted contents.
Existential target subjects and claims appearing only inside quotes do not qualify.

### Triple terms without a meaning

A true target triple must have resource-valued endpoints. Recursively evaluating
`<<(s q o)>>` requires a tuple in the graph of `IT`, whose domain is
`IR × IP × IR`. In the selective completion above, a fixed ordinary named `q`
not forced into `B` has a resource denotation but is outside `IP`. No assignment
to target blanks can supply the missing constructor tuple. Structural induction
on nested triple terms equates this relational evaluation with the compositional
semantics: failure at that predicate prevents a value for every enclosing triple
term and therefore prevents truth of the root. No out-of-domain constructor value
is invented. Total IRI interpretation alone does not make every name a property.

Proposition-to-Property only adds constructor outputs to `IP`, leaving names that nothing forces into it
outside. Resource-to-Class holds because `IC = IR`.
