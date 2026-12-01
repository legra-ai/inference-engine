---
title: RDFS decisions with schema
permalink: /rdfs-schema/
nav_order: 11
grapharch:
  subject: urn:inference-engine:docs:rdfs-schema
---
# RDFS decisions with ordinary schema

`entailment::Rdfs12SchemaEntailment` can prove that a relationship does not follow
from a source containing subclass, subproperty, domain and range declarations.
It completes the existing structural rule executor before checking the target.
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
- The three source schema forms from [Checked entailment decisions](rdfs-ground.md).

Other asserted standard schema remains unsupported. In particular, custom schema
edges into reserved classes or properties are not admitted. Quoted declarations
are data; they do not become asserted schema. The complete target is admitted,
including nested terms, before rule execution starts.

An ordinary-predicate target can receive a positive or negative decision. A
target containing standard predicates is disproved if its ordinary projection
fails. A matching projection leaves those other constraints unresolved and
returns `Unsupported`. Later source/context procedures can still supply a positive
proof; an unsupported result is never a negative answer.

The original `Rdfs12FragmentEntailment::check` stays read-only and keeps its
stricter source grammar and selective-property/triple-term certificates. Those
certificates are not used on this larger source grammar.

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

This supplies an RDFS model of the selected source. The completed structural
executor contains every asserted ordinary pair propagated along its subproperty
paths. Exhaustive failure of consistent matching against that closure therefore
also fails in this model. The model disproves the ordinary projection and hence
the entire target. Fresh, injective source term interpretations are a choice in
this countermodel, not a unique-name assumption about all RDF interpretations.

This argument uses the pinned
[RDF 1.2 Semantics draft](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/)
and the authored ordinary-schema contract published with `rdf-reasoning` 2.17.7.
It does not claim that the fourteen-clause closure is full RDFS saturation.

## Failures, limits and testing

Admission, identity probes, structural execution and matching have explicit
budgets. Identity-probe work is carried into the same matching budget rather
than resetting it. Storage failures, cancellation and exhaustion are errors,
including failures after useful consequences have been staged. No partial rule
run becomes non-entailment. Discard failed scratch; a retry seeded with extra
partial-closure rows is rejected against the original source.

The shared revision-4 manifest has 24 authored cases: 16 positive and 8 negative
decisions. Dedicated regressions cover chains/cycles, domain non-reversal, nested
and shared blanks, retained strict guards, foreign scratch, and late errors.

Four additional tests use real persisted Oxigraph/RocksDB relations. They exercise
selected-graph isolation, reopen and deletion invalidation, frozen input epochs,
foreign scratch rejection, and generalized tuples under one shared key domain.
Their vocabulary, consequences and snapshot count are explicitly capped. Native
snapshots copy these small backing relations on disk; this is acceptance evidence
for the contract, not qualification of an arbitrary production adapter or a
large-dataset performance claim.

```sh
cargo test --locked --test rdf12_authored --test ordinary_schema
cargo test --locked --test ordinary_schema_admission --test ordinary_schema_faults
cargo test --locked --features oxigraph-disk-tests --test ordinary_schema_disk
```
