---
title: Graphs with a schema
permalink: /rdfs-schema/
parent: Rust library
nav_order: 5
grapharch:
  subject: urn:inference-engine:docs:rdfs-schema
---
# Does one graph follow from another, with a schema?

`entailment::Rdfs12SchemaEntailment` does the same as [the version for simple graphs](rdfs-ground.md), for data that also has
subclasses, subproperties, domains and ranges. It answers two questions:

- Does this graph (the *target*) follow from my data (the *source*)? It can say yes and no.
- Is my data free of contradictions?

For example, take this data:

```turtle
@prefix : <urn:example:> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
:a :p :b .
:p rdfs:subPropertyOf :q .
:q rdfs:domain :C .
:r rdfs:domain :C .
```

It follows that `:a :q :b`, and that `:a` is a `:C`. It does not follow that `:a :r :b`. The domain of `:r` says what is true about
things that have `:r`. It does not say that every `:C` has an `:r`. If you add `:q rdfs:subPropertyOf :r`, it does follow.

## Which graphs it can handle

Your own names are those that are not from RDF, RDFS or XSD. The source can have:

- facts with your own properties, also with triple terms
- `rdfs:subClassOf` and `rdfs:subPropertyOf` between your own names
- `rdfs:domain` and `rdfs:range` for your own properties. The class can be your own, `rdfs:Literal`, one of the three basic
  text datatypes, or a datatype that you choose with `run_selected`
- `rdf:type` with a class of your own, `rdfs:Class`, `rdf:Statement`, or one of the datatypes above
- `rdf:subject`, `rdf:predicate`, `rdf:object` and `rdfs:member`
- a class of your own as an extra `rdfs:domain` of `rdf:type`
- the three kinds of triples that [the simple version](rdfs-ground.md#which-graphs-it-can-handle) allows

`rdfs:Property` is also allowed as a class, but it is not the same as `rdf:Property`. Neither graph can have literals. To
[check for contradictions](#check-your-data-for-contradictions), your data can have them as objects.

You cannot change the meaning of RDFS itself, for example by making a class of your own a superclass of `rdfs:Class`. If the
source has something else, the answer is `Unsupported`, with the triple that is the problem.

The target can have any property. If all of them are your own, you get yes or no. It can also say no if the target has:

| In the target | It does not follow if |
| --- | --- |
| A domain or range for names of your own | The source does not state exactly that. |
| A subclass or subproperty, with two different names of your own | There is no path from the one to the other. |
| `rdf:_1`, `rdf:_2` and so on as the property | Always, since the source cannot have them. `:a rdfs:member :b` does not say at which position. |
| `rdf:type` with a datatype or `rdfs:Literal` | The term does not have to be such a value. This can also be a yes. |

For other triples from RDF and RDFS the answer is `Unsupported`, if the rest matches.

Two things that often surprise people:

- If `:p` has the domain `:A`, and `:A` is a subclass of `:B`, then everything with a `:p` is a `:B`. But
  `:p rdfs:domain :B` does not follow in RDFS. (In [OWL 2 RL](owl2-rl.md) it does: `scm-dom1`.)
- If two nodes both describe the same triple with `rdf:subject`, `rdf:predicate` and `rdf:object`, they are still two nodes. A
  fact about one is not a fact about the other. And the triple that they describe is not a fact.

## Ask a question

```rust
use inference_engine::entailment::Rdfs12SchemaEntailment;

let outcome = Rdfs12SchemaEntailment::new(fragment_limits, structural_limits)
    .run(&source_snapshot, &mut scratch, &target_snapshot, &access)
    .await?;
```

`scratch` is a new `ReasoningStore` that starts with exactly the facts of the source. The engine checks that first, then runs
the rules of `rdfs-core` in it, and then looks for the target. It does not need a copy in memory: your store can read the
source from where it is, and keep only the new facts itself.

- Source, target and scratch use the same keys for terms.
- Source and target must not change during the call, also not when you write to scratch.
- If the call fails, throw scratch away. You cannot use it again.
- If the answer is `NotEntailed`, `refutation` says why, and for most reasons which triple does not follow.
- With datatypes that you chose there is one more answer, `Inconsistent`: your data has a contradiction.
- Keep the answer together with the versions of the graphs, the engine and the rules. Before you use it, check that the graphs
  have not changed. A stored report is not a proof by itself.

## Check your data for contradictions

```rust
use inference_engine::entailment::Rdfs12SchemaConsistencyOutcome;

match checker.check_consistency(&source_snapshot, &access, maximum_literal_bytes).await? {
    Rdfs12SchemaConsistencyOutcome::Consistent(report) => {
        // The data has no contradiction under RDFS.
    }
    Rdfs12SchemaConsistencyOutcome::Unsupported { restriction, occurrence } => {
        // The engine cannot tell. The data has something that it does not support.
    }
    Rdfs12SchemaConsistencyOutcome::Inconsistent { report, diagnostic } => {
        // A literal is wrong for its datatype.
    }
}
```

This only reads your data. It runs no rules and needs no scratch. Here the data can have literals as objects, and each is
checked. Only the three basic text datatypes count, so a wrong `xsd:integer` is not a contradiction here. For more datatypes,
see [Values of datatypes](numeric-datatypes.md#find-contradictions).

In RDFS something can be a property and a class at the same time. That is not a contradiction.

`Consistent` is only about contradictions. It does not tell you what follows.
[Why the model exists](design/numeric-values.md#why-the-model-exists) has the proof.

## Value cases

Some datatypes have only a few values. Then RDFS can say something that no single rule finds:

```turtle
:p rdfs:range xsd:yearMonthDuration, xsd:dayTimeDuration .
:s :p :q1, :q2 .
:q2 rdfs:subPropertyOf :r .
:u :q1 :v .
```

Everything with both types is the duration of zero, because no other value has both. So `:q1` and `:q2` are the same, and it
follows that `:u :r :v`. In the same way, three things cannot all be different if each is an `xsd:boolean`.

`run_selected` finds this by trying each possible choice of values:

1. It runs the rules once on your data.
2. It lists the things that can only have a few values, and the choices for them.
3. For each choice it opens an empty scratch with `ValueCaseStore::open_case`, which also reads the facts of step 1. It adds the
   types of the chosen values and what follows from them.
4. If that limits the values of more things, it makes choices for those too.
5. It looks for the target in each case. If the target is missing in one of them, it does not follow. If it is there in all of
   them, it follows. If no choice is possible, the data has a contradiction.

`ValueModelLimits` limits how many things get a value and how many cases there are. If a limit is reached you get the error
`ValueModels`, and no answer. `Rdfs12SchemaReport::values` has the number of cases.

There is one more reason for `Unsupported` here, `DatatypeRestrictedExtension`. You get it if a choice makes a triple term, a part
of a triple term with a datatype, or a name from RDF, RDFS or XSD the same as something else.

## Limits and errors

There are limits for reading the graphs, for the rules, and for the search. If one is reached, if a read fails or if the call is
cancelled, you get an error and never a no. The graphs are always read to the end, also when the answer is known.

## How it is tested

The [24 cases from `rdf-reasoning`](conformance.md#our-own-tests) include graphs with a schema. More tests are about circles of
subclasses, errors at the last moment, and stores that give wrong answers. Some tests use a real database on disk: they add and
remove facts, close and open the database, and check that other named graphs have no influence. The graphs are small, so this says
nothing about speed.

```sh
cargo test --locked --test rdf12_authored --test ordinary_schema
cargo test --locked --test ordinary_schema_admission --test ordinary_schema_faults
cargo test --locked --test schema_declarations --test schema_declaration_faults
cargo test --locked --test schema_container
cargo test --locked --test schema_subclass --test schema_subclass_faults
cargo test --locked --features oxigraph-disk-tests --test ordinary_schema_disk
cargo test --locked --test ordinary_schema_consistency --test ordinary_consistency_faults
cargo test --locked --features oxigraph-disk-tests --test ordinary_consistency_disk
```

## Why a "no" is correct

This part is the mathematical proof. You do not need it to use the library.

As for [simple graphs](rdfs-ground.md#why-a-no-is-correct), it builds an interpretation in which the source is true and the target
is false. *Ordinary* names are your own names, and *reserved* names are those from RDF, RDFS and XSD.

### The interpretation

Under this source grammar, an ordinary property's extension can consist exactly
of the asserted data propagated along ordinary subproperty paths. Give ordinary
classes the whole resource domain. Their subclass, domain, range and type
requirements then hold without adding any ordinary property pairs.

Complete the standard vocabulary as in the read-only fragment's fresh-atom,
free-constructor model, retaining the fixed default datatype classes and the
required standard relations. Add the admitted ordinary schema edges to the
appropriate relations and close subclass/subproperty edges transitively. Reserved
and ordinary subproperty paths cannot join under the admission guards.
Explicit Class membership holds because this model makes every resource a class.
Choose the unconstrained legacy `rdfs:Property` class extension to be the whole
resource domain too, while retaining the actual IRI and all fixed standard meanings.

For reification descriptions, give `rdf:Statement` the whole resource domain and
give each of the three field relations exactly its asserted source pairs. Their
standard Statement/Resource domain and range conditions hold. No standard
nonidentity subproperty edge connects these field relations to ordinary
properties, and custom reserved endpoints stay excluded. Thus their source pairs
require no new ordinary property pairs. The model can still interpret distinct
describing names as distinct resources, even when all three description fields
agree. This uses the semantic conditions in
[RDF 1.2 Semantics, section 9](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/#rdfs_interpretations).

This supplies an RDFS model of the selected source. The completed structural
executor contains every asserted ordinary pair propagated along its subproperty
paths. Exhaustive failure of consistent matching against that closure therefore
also fails in this model. The model disproves the ordinary projection and hence
the entire target. Fresh, injective source term interpretations are a choice in
this countermodel, not a unique-name assumption about all RDF interpretations.

### Positions in a container

Extend the model by giving `rdfs:member` exactly its asserted source pairs and
every canonical `rdf:_n` property an empty relation. Their required inclusion in
`rdfs:member` then holds. Their standard domains/ranges, and those of `rdfs:member`,
are Resource; its extension is the whole domain. Retain the canonical numbered
property denotations in ContainerMembershipProperty and the required subproperty
edges. No other class meanings or ordinary property extensions change.

Source admission excludes numbered membership predicates, membership-class
assertions and custom subproperty paths into or out of reserved predicates.
Thus no admitted source assertion forces a numbered pair. Any root target
`rdf:_n` pair is false in this model for every blank assignment; one such root
disproves the conjunction. A numbered predicate occurring only inside a triple
term is not an assertion and does not supply this certificate.

### Domains and ranges

In this model, the domain and range relations contain exactly their standard
axiomatic pairs and admitted asserted declarations. Universal ordinary class
extensions satisfy their requirements without adding more pairs. Because custom
subproperty paths into reserved relations are excluded, no admitted rule forces
additional domain/range pairs. Thus an absent ground declaration with ordinary
named endpoints is false in this model; one false conjunct disproves the whole target.

### Subclasses

Take a source with `:X rdf:type rdfs:Class` and `rdf:type rdfs:domain :Y`. Everything that has a type is then a `:Y`, but
`:X rdfs:subClassOf :Y` does not follow.

The existing model gives `:Y`, like every ordinary class, the whole resource
domain. That satisfies the additional domain of `rdf:type`; fixed datatype and
Literal extensions keep their specified meanings. The subclass relation is the
reflexive/transitive completion of actual admitted subclass declarations, the
standard axioms, and the required class-to-Resource pairs.

For distinct ordinary named endpoints, the only paths in that model are paths
through asserted ordinary subclass declarations. Identity contributes only
diagonal pairs. Standard paths, including the admitted Resource-to-Class edge,
cannot return to an ordinary endpoint because source admission excludes those
reserved schema exits. The new domain pair belongs to the domain relation and
does not add a subclass edge.

The closure of `rdfs-core` contains every such path. So if the pair is not there, it is false in this interpretation. A class is
always a subclass of itself here, so the proof does not cover such pairs.

### Subproperties

The model's subproperty relation is the reflexive/transitive completion of the
admitted ordinary subproperty edges and the standard pairs. Admission excludes
custom edges into or out of reserved properties, so the only path between two
distinct ordinary named properties goes through asserted ordinary edges. The
completed `rdfs-core` closure contains every such path. If an exact closure probe
finds no pair, the target pair is false in the model. A property is always a
subproperty of itself here, so the proof does not cover such pairs. A property that
is never used does not become a subproperty of others. For example, the source

```turtle
:p a rdf:Property ; rdfs:range xsd:integer, xsd:string .
:q a rdf:Property .
```

gives `:p` an empty extension under a map that recognizes both disjoint
datatypes, but `:p rdfs:subPropertyOf :q` is not entailed.

### Datatypes as domain or range

A domain or range declaration into a fixed datatype class constrains the
subjects or objects of the property's pairs to that datatype's value space.
In this model, an ordinary property's extension is exactly its asserted pairs
propagated along subproperty paths. Every such pair is in the closure. After
closure, `run_selected` scans every closure resource typed by a mapped
datatype. An empty extension satisfies the declaration, together with every
other declaration into any fixed class, without changing any interpretation. The declaration still belongs to
the domain or range relation, and the property and class keep their
standard memberships.

A used declaration types resources of the closure by datatypes. Each such
resource is reinterpreted as a fresh literal value, distinct from every other
element: a value of the profile region holding exactly the datatypes that
contain all values its typing allows ([RDF entailment](design/rdf-entailment.md#resources-denoting-literal-values)). Those typings are entailed and
staged, and the closure is completed again, so superclasses follow. The
reinterpretation is injective, so every other relation of the model is
unchanged, and ordinary classes, being universal, contain the value. Typings
sharing no value, or a typed datatype IRI, make the source `Inconsistent`.
When no distinct value of that region exists for every resource, the values are
chosen by cases, as described in the next section. A resource typed only by `rdfs:Literal` keeps its own denotation: RDF 1.2
defines LV as `ICEXT(I(rdfs:Literal))`, which may contain it.
Disjoint ranges, as in the example above, make every use of the property
inconsistent; an unused property stays decided as before.

### All cases of values

Let σ be a completed path of choices and M_σ the
ordinary-schema model of the source with σ's equalities applied and its typings
added.

- *Every M_σ is a model of the source.* Replacing equal names by one
  representative gives another source of the same admitted grammar, because only
  ordinary names and blanks are replaced. Every resource has a value whose
  datatypes are exactly its closed typings, and distinct resources have distinct
  values: a fixed value was chosen within its region's capacity, and every other
  typed resource has an ample minimal region. The argument for one model above
  then applies unchanged. A refutation in M_σ is therefore a countermodel.
- *The cases cover every model.* Let I be a model of the source. Follow, at each
  level, the choice that gives each constrained resource the region of its value
  in I and equates two resources of a tight region exactly when I does; a skipped,
  dominated choice is replaced by the ample one below it, whose typings I also
  satisfies. All equalities and typings assumed on this path hold in I. The rules
  are sound, so every consequence holds in I too; the path does not end in a
  contradiction and leads to some M_σ. Mapping each element of M_σ to what its
  names denote in I preserves every closure triple. A target projection that
  matches the closure of every case therefore holds in every model.

Each level fixes at least one more resource, so the search ends.

### Datatypes in the target

A target triple `x rdf:type D`, with `D` a datatype class or `rdfs:Literal`, is
matched together with the ordinary projection. In M_σ a term belongs to a mapped
datatype exactly when the closure types it so, because membership is
membership in the value space. A failed match is the refutation
`DatatypeProjection`. Two shapes are decided without a source term:

- A target blank with datatype typings and no ordinary triple can denote any
  value. Its typings hold in every model when the datatypes share a value, and in
  none otherwise: `_:x a xsd:byte, xsd:unsignedByte` is always entailed.
- A datatype IRI outside the selected map has no known value space, so a model
  exists in which nothing named by the source belongs to it. The typing is not
  entailed.

A target that also types `x` by an ordinary class stays
`UnresolvedStandardConstraint` when the rest matches.
