---
title: RDFS decisions with schema
permalink: /rdfs-schema/
parent: Rust library
nav_order: 5
grapharch:
  subject: urn:inference-engine:docs:rdfs-schema
---
# RDFS decisions with ordinary schema

`entailment::Rdfs12SchemaEntailment` can prove that a relationship does not follow
from a source containing subclass, subproperty, domain and range declarations.
It completes the existing structural rule executor before checking the target.
Its read-only `check_consistency` method can also confirm that a source within
this grammar is consistent: there is an RDFS interpretation satisfying its facts.
This expands the supported decision fragment; full RDFS 1.2 remains in development.

For example, consider:

```turtle
@prefix : <urn:example:> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
:a :p :b .
:p rdfs:subPropertyOf :q .
:q rdfs:domain :C .
:r rdfs:domain :C .
```

The source implies `:a :q :b` and that `:a` belongs to `:C`. It does not imply
`:a :r :b`: a domain declaration does not create relationships in the reverse
direction. Adding `:q rdfs:subPropertyOf :r` makes that relationship follow.

## Supported source and target

Both graphs must be literal-free normative RDF. Here, **ordinary** means an IRI
outside the RDF, RDFS and XSD namespaces. Source roots may contain:

- Data with an ordinary predicate, including nested triple terms in object position.
- Subclass or subproperty declarations with ordinary named endpoints.
- Domain or range declarations with an ordinary named property and class.
- Type assertions into an ordinary named class, with a normative named or blank subject.
- Type assertions into `rdfs:Class` or the unconstrained legacy name
  `rdfs:Property`. The latter is a different IRI from `rdf:Property`, not an alias.
- The three source schema forms from [Checked entailment decisions](rdfs-ground.md).
- Literal-free descriptions using `rdf:subject`, `rdf:predicate`, `rdf:object`
  and type assertions into `rdf:Statement`.
- Literal-free `rdfs:member` assertions.
- An additional `rdfs:domain` for `rdf:type`, naming an ordinary class.
- A domain or range declaration from an ordinary named property into a fixed
  datatype class: `xsd:string`, `rdf:langString`, `rdf:dirLangString`,
  `rdfs:Literal`, or a datatype selected through `run_selected`. Resources it
  types denote literal values (see [below](#fixed-datatype-declarations)).
- Type assertions into a fixed datatype class, for any normative subject.

Other asserted standard schema remains unsupported. In particular, custom schema
edges into reserved classes or properties are not admitted. Quoted declarations
are data; they do not become asserted schema. The complete target is admitted,
including nested terms, before rule execution starts.

Reification descriptions do not assert their described triple or identify two
resources with the same description. A property asserted about one describing
resource need not hold for the other. These fields are distinct from RDF 1.2
`rdf:reifies` and proposition membership, which are outside this source grammar.

An ordinary-predicate target can receive a positive or negative decision. A
target containing standard predicates is disproved if its ordinary projection
fails. It can also be disproved by a ground domain/range declaration with ordinary
named endpoints that is absent from the asserted source, as explained below.
It can also disprove any target root with a canonical numbered membership
predicate such as `rdf:_1`, including roots with blank-node endpoints.
A missing subclass or subproperty path between distinct ordinary named endpoints
can also disprove the target, after checking the completed structural closure.
Target typings into `rdfs:Literal` and datatype classes are decided, positively
or negatively; see [below](#target-typings-into-datatype-classes).
Other standard constraints with a matching projection return `Unsupported`.
Later source/context procedures can still supply a positive
proof; an unsupported result is never a negative answer.

The original `Rdfs12FragmentEntailment::check` stays read-only and keeps its
stricter source grammar and selective-property/triple-term certificates. Those
certificates are not used on this larger source grammar.

## Checking source consistency

A property can also be a class. For example, declaring `:foo` to be a property
and `:bar` to be a subclass of `:foo` is consistent. RDFS does not require those
roles to be separate.

```rust
use inference_engine::entailment::Rdfs12SchemaConsistencyOutcome;

match checker.check_consistency(&source_snapshot, &access, maximum_literal_bytes).await? {
    Rdfs12SchemaConsistencyOutcome::Consistent(report) => {
        // Keep the selected source snapshot and term-domain identities with report.
    }
    Rdfs12SchemaConsistencyOutcome::Unsupported { restriction, occurrence } => {
        // No verdict: the source is outside this model theorem.
    }
    Rdfs12SchemaConsistencyOutcome::Inconsistent { report, diagnostic } => {
        // One recognized ill-typed literal is retained after complete source EOF.
    }
}
```

This method validates every root and nested term in the selected source, using
the source grammar above extended with object literals. Each literal's metadata
and streamed UTF-8 payload are checked through EOF with the shared validator.
The extended model in [ADR 0005](adr/0005-default-map-source-consistency.md)
establishes consistency when recognized literals are well-typed. A recognized
ill-typed literal supplies an inconsistency witness. The empty source is covered.
No target, rule closure or scratch graph is needed. Traversal and IRI budgets
apply alongside the aggregate lexical-byte budget; matching and structural
limits are unused.

The contract uses RDF 1.2's mandatory default datatype map. Additional recognized
datatypes or disabling a mandatory datatype require a different procedure.
Unrecognized literals have opaque denotations; a malformed integer lexical form
does not imply inconsistency when integer is outside the map. Literal subjects
and predicates and excluded schema stay unsupported. This model-existence result
does not extend the literal-free negative-entailment procedures. An empty
diagnostic list or a successful preparation run alone does not prove consistency.

The source and dictionary must stay immutable through the complete attempt.
Late reads, metadata failures, cancellation and exhausted budgets prevent either
semantic result, including after a pending lexical diagnostic. A missing reader
for an appearing literal is an access error. The zero-byte budget permits only
empty payloads verified through EOF. Keep source/snapshot, term-domain and implementation
identities with the returned report. Its counters and diagnostic can be serialized;
deserialization does not validate a proof against a graph. This Rust API
does not change the CLI's selected rule profiles.

## Storage and input identity

Use a fresh, exclusive `ReasoningStore` whose initial relation is exactly the
selected asserted source. An adapter may expose those immutable assertions plus
an empty spilled inference overlay; no in-memory graph copy is required.

```rust
use inference_engine::entailment::Rdfs12SchemaEntailment;

let outcome = Rdfs12SchemaEntailment::new(fragment_limits, structural_limits)
    .run(&source_snapshot, &mut scratch, &target_snapshot, &access)
    .await?;
```

All three relations and the accessor must share one stable term-identity domain,
including scoped blanks and recursive triple terms. Independently allocated
dictionaries are not translated or reconciled. Source and target snapshots must
stay immutable while scratch is written. A live view that changes with scratch
does not satisfy `TripleSource`.

Before writes, the checker streams both initial inclusions using exact probes.
Missing or foreign scratch rows, malformed probes, and late probe errors abort
the attempt. This validates relation equality within the shared identity domain;
it does not establish the domain's identity cryptographically.

The checker then runs the existing `rdfs-core` executor to an actual fixpoint,
takes its immutable closure snapshot, and uses the existing consistent matcher.
One target blank retains the same binding across all roots and nested terms.
The original asserted input is not modified; only the caller's isolated scratch
receives derived tuples, including generalized internal facts.

Keep the source/target snapshot identities, `rdfs-core` profile revision,
implementation and rule-catalogue identities alongside the result. The report
contains completed structural counters and matching work. Serialized counters
are observations, not independently trusted proof certificates. The caller still
checks input currentness before publishing its own inference contribution.

`NotEntailed { report, refutation }` distinguishes a failed ordinary projection,
an absent domain/range declaration, an empty numbered membership relation, and
an absent subclass path. These specific refutations record the exact original
target root-predicate occurrence.
`report.search_steps` includes initial identity checks, matching and checked
schema-target work; `report.matching.steps`
ends with matching. Serialized observations are not independently trusted proofs.

## Why a negative decision is justified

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

### Numbered container membership

`:a rdfs:member :b` does not imply `:a rdf:_1 :b`, or membership at any other
numbered position. The standard subproperty condition goes from each numbered
property to `rdfs:member`; it does not require the reverse implication.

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

Canonical names are checked by the shared `rdf-reasoning::Rdf12ContainerProperty`
type: positive decimal suffix, no leading zeros, no machine-integer size limit.
The normal IRI-byte budget still applies. Names such as `rdf:_0` and `rdf:_01`
do not receive this certificate. After finding evidence, the complete target
scan still reaches EOF under the same cumulative work budget. Late errors or
cancellation prevent a verdict. Sources containing actual numbered assertions
remain outside this countermodel; existing source/context procedures can still
prove supported positive container consequences.

### Domain and range declarations

Suppose `:p rdfs:domain :A` and `:A rdfs:subClassOf :B`. Every `:p` subject then
belongs to both classes. That does not require the separate declaration
`:p rdfs:domain :B`. The same distinction applies to range and to subproperty
inclusions: valid extension inclusions do not force new declaration pairs.

In this model, the domain and range relations contain exactly their standard
axiomatic pairs and admitted asserted declarations. Universal ordinary class
extensions satisfy their requirements without adding more pairs. Because custom
subproperty paths into reserved relations are excluded, no admitted rule forces
additional domain/range pairs. Thus an absent ground declaration with ordinary
named endpoints is false in this model; one false conjunct disproves the whole target.

After full source/target admission, fresh-scratch checks, closure and matching,
the checker streams all target candidates and probes the original immutable
asserted source by exact tuple. Both present and absent probes must reach EOF.
A present first candidate does not hide a later absent one. After finding evidence,
the target scan still runs to EOF, with cancellation and errors checked throughout.
Only one candidate, one probe cursor and the first observation are retained.
Quoted declarations do not count as assertions; existential or reserved endpoints
do not receive this ground certificate. Finding a declaration proves neither
the entire target nor any unresolved tail.

### Class membership and subclass paths

Consider this source:

```turtle
:X rdf:type rdfs:Class .
rdf:type rdfs:domain :Y .
```

The domain constrains every subject of `rdf:type` to belong to `:Y`. It does not
require the declaration `:X rdfs:subClassOf :Y`. Class-extension inclusion is a
necessary condition for a subclass pair, not a rule requiring every such pair.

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

The completed `rdfs-core` closure contains every asserted ordinary subclass path.
An exhausted exact probe finding no pair there therefore supplies a countermodel
for a distinct ordinary named target pair. Multi-hop and cyclic bridges are
checked in that completed closure. Domain/range declaration probes continue to
use the original asserted source.

Self-pairs are excluded from this certificate: the chosen model makes every
resource a class and includes every reflexive subclass pair, even when the core
does not prove it. Existential and reserved endpoints are also outside this
named-endpoint criterion. A present path leaves other target constraints
unresolved; it does not prove the complete target. Closure probes and target EOF
share the existing cumulative meter and error/cancellation checks.

This argument uses the pinned
[RDF 1.2 Semantics draft](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/)
and the authored ordinary-schema contract published with `rdf-reasoning` 2.17.7.
It does not claim that the fourteen-clause closure is full RDFS saturation.

The same existence-of-model argument justifies `check_consistency` after complete
source admission, without computing the model or running those fourteen clauses.
In particular, actual admitted subclass pairs are included in the model's
subclass relation; merely making class extensions universal would not establish
those asserted pairs. The fixed datatype, Literal and Proposition extensions
retain their specified meanings, rather than becoming universal ordinary classes.

### Subproperty paths

The model's subproperty relation is the reflexive/transitive completion of the
admitted ordinary subproperty edges and the standard pairs. Admission excludes
custom edges into or out of reserved properties, so the only path between two
distinct ordinary named properties goes through asserted ordinary edges. The
completed `rdfs-core` closure contains every such path. If an exact closure probe
finds no pair, the target pair is false in the model. Self-pairs are outside this
certificate, as with subclass pairs. Subproperty semantics are intensional: an
empty or included extension never adds a pair. For example, the source

```turtle
:p a rdf:Property ; rdfs:range xsd:integer, xsd:string .
:q a rdf:Property .
```

gives `:p` an empty extension under a map that recognizes both disjoint
datatypes, but `:p rdfs:subPropertyOf :q` is not entailed.

### Fixed-datatype declarations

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
contain all values its typing allows (ADR 0007). Those typings are entailed and
staged, and the closure is completed again, so superclasses follow. The
reinterpretation is injective, so every other relation of the model is
unchanged, and ordinary classes, being universal, contain the value. Typings
sharing no value, or a typed datatype IRI, make the source `Inconsistent`.
When no distinct value of that region exists for every resource, the values are
chosen by cases, as described in the next section. A resource typed only by `rdfs:Literal` keeps its own denotation: RDF 1.2
defines LV as `ICEXT(I(rdfs:Literal))`, which may contain it.
Disjoint ranges, as in the example above, make every use of the property
inconsistent; an unused property stays decided as before.

### Value cases

Three objects of an `xsd:boolean` range cannot all differ, and `xsd:integer`
with `negativeInteger` and `nonNegativeInteger` selected has no value that lies
in neither. As under the [RDF regime](adr/0007-rdf-entailment-regime.md), the
target is then entailed exactly when it holds for every possible choice of
values. Under RDFS a choice also has consequences: when two resources share a
value, a declaration about one, used as a property or class, applies to the
other. Each case is therefore closed separately.

```turtle
:p rdfs:range xsd:yearMonthDuration, xsd:dayTimeDuration .
:s :p :q1, :q2 .
:q2 rdfs:subPropertyOf :r .
:u :q1 :v .
```

The zero duration is the only value of both datatypes, so `:q1` and `:q2` are
the same property and `:u :r :v` is entailed.

`run_selected` works as follows:

1. It closes the source once, in the caller's scratch store.
2. It enumerates the value choices of the *constrained* resources, using the
   shared rules of ADR 0007: a new value of a region, a value already chosen, and
   no choice dominated by a larger one.
3. For each case it opens empty scratch with `ValueCaseStore::open_case`. The case
   reads the closure of step 1 through its equalities and writes only its own
   consequences: the typings of the chosen values and what the rules derive.
4. The consequences can constrain more resources. Their values are chosen in the
   same way, depth-first, until none is left or a typing has no value.
5. In each remaining case the target is checked as before. The first case that
   refutes it is a countermodel. A source without any consistent case is
   `Inconsistent`.

`ValueModelLimits` bounds the resources whose values are fixed along one path and
the number of closed cases. Exhaustion is a `ValueModels` error, never a verdict.
`Rdfs12SchemaReport::values` counts the cases.

`DatatypeRestrictedExtension` remains for two shapes: a case that would equate a
triple term, or an IRI of the RDF, RDFS or XSD namespaces, with another resource;
and a case that equates a component of a triple term which is itself typed by a
datatype.
A triple term equals another one only when their components are equal, and a
reserved name has conditions of its own; this model represents neither equality.
Such a case never hides a countermodel found in another case.

**Why this is correct.** Let σ be a completed path of choices and M_σ the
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

### Target typings into datatype classes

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

## Failures, limits and testing

Admission, identity probes, structural execution and matching have explicit
budgets. Identity, matching and schema-target work share one cumulative
search budget. Storage failures, cancellation and exhaustion are errors,
including failures after useful consequences have been staged. No partial rule
run becomes non-entailment. Discard failed scratch; a retry seeded with extra
partial-closure rows is rejected against the original source.

The shared revision-4 manifest has 24 authored cases: 16 positive and 8 negative
decisions. Dedicated regressions cover chains/cycles, domain non-reversal, nested
and shared blanks, retained strict guards, foreign scratch, and late errors.

Eight additional tests use real persisted Oxigraph/RocksDB relations. They exercise
selected-graph isolation, reopen and deletion invalidation, frozen input epochs,
foreign scratch rejection, and generalized tuples under one shared key domain.
Reification descriptions are also checked after reopen, insertion/deletion of an
actual property assertion, and exclusion of an identical assertion in a foreign graph.
Ground domain/range probes likewise check selected-source insertion/deletion after
reopen while an identical foreign declaration remains excluded.
Numbered membership checks also survive reopen and ignore foreign numbered
assertions. Inserting a numbered assertion into the selected source invalidates
this model's admission; deleting it restores the negative result.
A subclass fixture adds/removes a two-hop bridge in the selected source after
reopen. The completed closure changes accordingly while the same foreign bridge
remains excluded; raw source absence is never used as absence of a path.
Their vocabulary, consequences and snapshot count are explicitly capped. Native
snapshots copy these small backing relations on disk; this is acceptance evidence
for the contract, not qualification of an arbitrary production adapter or a
large-dataset performance claim.

A separate persisted consistency test checks the class/property example across
reopen, insertion/deletion of excluded schema, a foreign graph and frozen source
snapshots. It reads native tuples through the existing asynchronous adapter.
The memory and fault tests additionally cover recursive literals, generalized
positions, reserved schema endpoints, metadata faults, final EOF cancellation
and traversal limits. The reported result never relies on cache absence.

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
