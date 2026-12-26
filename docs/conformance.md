---
title: Conformance and testing
permalink: /conformance/
nav_order: 6
grapharch:
  subject: urn:inference-engine:docs:conformance
---
# Conformance and testing

Conformance means implementing the behavior required by a standard. Our tests
check particular parts of that behavior. Passing a set of examples is useful
evidence, but does not establish that every permitted input is handled correctly.

**Full RDF 1.2 and RDFS 1.2 conformance remain in development.** The current tests
cover working parts of the engine and expose the boundaries of those parts.

## Java OWLAPI reasoning capabilities

The pinned Java interfaces describe workflows to support. The conformance
tests above document the engine's implemented RDF and SHACL behavior.

| Java capability | Engine evidence and remaining work |
| --- | --- |
| Entailment and consistency queries. [OWLReasoner](https://github.com/owlcs/owlapi/blob/dee53400f3da0fe009bd50af1285b28095fa5178/api/src/main/java/org/semanticweb/owlapi/reasoner/OWLReasoner.java) | [Simple entailment](../tests/simple_entailment.rs) and [persisted consistency tests](../tests/ordinary_consistency_disk.rs) cover specific RDF fragments. For OWL reasoning, define profile and semantics explicitly and qualify positive, negative and unsupported cases separately. [OWL 2 RL](owl2-rl.md) has the W3C results for its rules on RDF graphs. OWL ontology queries under Direct Semantics require separate acceptance evidence. |
| Classification and retrieval of equivalent classes, types and instances. [OWLReasoner](https://github.com/owlcs/owlapi/blob/dee53400f3da0fe009bd50af1285b28095fa5178/api/src/main/java/org/semanticweb/owlapi/reasoner/OWLReasoner.java) | [RDFS subclass tests](../tests/subclass.rs) exercise a narrower relation. A reasoner-facing API needs tests for equivalent-class groups, direct versus transitive results and updates against the selected ontology snapshot. |
| Justifications for entailments. [ExplanationGenerator](https://github.com/owlcs/owlapi/blob/dee53400f3da0fe009bd50af1285b28095fa5178/tools/src/main/java/com/clarkparsia/owlapi/explanation/ExplanationGenerator.java) | An editor-facing justification contract needs to specify asserted premises, inferred dependencies and any minimality guarantees. A first test should recover the premises of a derived result after reopening persisted storage and distinguish unavailable evidence from a complete justification. |

Use the [storage and graph scope contract](adr/0001-datalog-kernel-storage-and-graph-scope.md)
for snapshot identity, on-demand reads and bounded working state.


## Current evidence

| Test set | Current result | What it establishes |
| --- | --- | --- |
| Pinned W3C RDF 1.2 simple-entailment cases | 19 pass | The tested simple-matching behavior, including `opaque-literal`, proved by `xsd:integer` value comparison inside a triple term. |
| Pinned W3C RDF 1.2 RDFS/default-map cases | 2 pass | Source triple-term proposition membership and the range of `rdf:reifies`, using the existing context/core executor and consistent matcher. |
| Pinned W3C RDF cases requesting extra datatypes | 8 pass | `Rdf12Entailment` with a selected map: seven `rdf:JSON` value decisions and the inconsistency of an ill-typed `xsd:integer` inside a triple term. |
| Inherited W3C main semantic manifest, measured under RDF 1.2/default and selected numeric and XMLLiteral value operations | 48 pass | All 48 active entries have recorded outcomes, including literal-bearing source consistency, class/property consistency, complete RDF-regime decisions and RDF/RDFS reification non-entailment. The [per-case matrix](rdfs-inherited.md) separates datatype, regime, negative-decision and consistency gaps. |
| Authored RDF 1.2 regressions, revision 4 | All 24 pass: 16 positive and 8 negative decisions | The covered source/context, triple-term, blank-node and countermodel behavior. These are project-authored cases, separate from official W3C conformance. |
| Authored literal-value countermodel cases | 27 pass: 9 RDF-regime (`tests/rdf12_value_models.rs`) and 18 RDFS (`tests/schema_datatype_values.rs`, `tests/schema_value_cases.rs`) | Resources denoting literal values: boolean exhaustion, forced equality in a one-value region, `byte` ∩ `unsignedByte` and empty intersections, typings entailed by intersections, equality with named literal values, case splits without a minimal region, disjoint typings, datatype IRIs as values, used domain/range declarations into datatype classes, RDFS value cases closed separately, target typings into datatype classes, and the remaining `DatatypeRestrictedExtension` shapes. Project-authored, separate from W3C conformance. |
| Generated RDF/RDFS agreement (`tests/schema_value_agreement.rs`) | 600 graphs agree | On graphs without declarations, where both regimes coincide, the RDFS value cases and the RDF value assignments give the same verdict. Every verdict occurs, with and without cases. |
| Materialized RDFS closure (`tests/rdfs_closure.rs`, `tests/rdfs_closure_propositions.rs`, `tests/rdfs_closure_agreement.rs`) | All agree | The [closure](adr/0009-rdfs-closure.md) and matching decide 35 inherited W3C entries as expected, and both RDF 1.2 RDFS entries. On generated graphs, 240 closures agree with the saturated source construction, and 324 decided questions of 400 agree with the RDFS decision procedure, which leaves the other 76 undecided. |
| Tolerant RDFS closure (`tests/rdfs_closure_tolerant.rs`, `tests/rdfs_closure_agreement.rs`) | All agree | On 320 generated graphs, the [tolerant closure](adr/0012-datatype-errors.md) equals the ordinary one for each consistent graph and reports a finding for each inconsistent one. |
| Run metadata (`tests/cli_metadata.rs`) | All pass | The SHACL report, PROV and DCAT of [ADR 0013](adr/0013-run-metadata.md) in all four formats, through pipes and with each option; `tests/cli_quality_link.rs` covers `dqv:hasQualityMetadata` and `--distribution`. |
| Command-line defaults (`tests/cli_defaults.rs`) | All agree | On 60 generated graphs, the default output is the complete closure without the triples that [ADR 0014](adr/0014-command-line-defaults.md) leaves out. |
| Pinned W3C SPARQL 1.2 RL cases, reading (`tests/sparql12_rl_w3c.rs`) | 319 of 319 pass: 212 syntax, 86 well-formedness and 21 stratification | [Rules](sparql-rl.md) of the pinned working draft are read and checked as expected. |
| Pinned W3C SPARQL 1.2 RL cases, evaluation (`tests/sparql12_rl_evaluation.rs`) | 75 of 75 pass | The command infers the expected graph in each case. The test has each case by name. |
| Random rules (`tests/sparql_rl_random.rs`, `tests/sparql_rl_not_library.rs`) | All agree | On 40 generated positive rule sets and 40 in layers with `NOT` the command gives the facts of an evaluation that tries every match, also with 1 MiB of memory, with the input shuffled, and with equal names. The library does so for 60 sets with `NOT`. Together with a named rule, each run either has a result that follows from itself, or ends with the error for a `NOT` that became wrong. |
| W3C suites for SHACL Core 1.0 and 1.2 (`src/engine/store/validation/tests/w3c.rs`) | 118 of 260 pass | [Checking shapes](cli.md#check-data-against-shapes) gives the expected results in these cases. The others need a part of SHACL that is not there yet; the test has a list with that part for each. |
| W3C tests for SHACL Inference Rules (`tests/shacl_rules_w3c.rs`) | 42 of 49 pass | The library infers the expected facts, gives the expected report, or refuses the rules for the reason that the test is about, with the [rules](cli.md#rules-in-shacl) in the data and apart from it. The others need a part that is not there yet; the test has a list with that part for each. |
| Random SHACL rules (`tests/shacl_rules_reference.rs`) | All agree | For 600 random rule sets the library infers the same as a literal reading of the draft, which runs each query for each target node in each round with another SPARQL engine, and for 300 more together with `rdfs-core`. The rules of 1,300 more have random conditions, with nested shapes. Those that never end are left out. |
| Random triple rules (`tests/shacl_triple_rules.rs`) | All agree | For 2,000 random triple rules the library infers what a plain evaluation of their node expressions gives, node by node, and refuses each rule that fails there. Rules with an expression that is not supported yet are left out. |
| Persisted Oxigraph/RocksDB fixtures | 29 pass | Selected-graph isolation, durable reopen, and changes after inserting or deleting relevant source facts in the test adapter, including numeric, float/double and int/XMLLiteral consistency, RDF-regime decisions, boolean value exhaustion, fixed-datatype declarations, RDFS value cases, reification checks over frozen sources and a closure read back after reopening. |

The W3C harness dispatches by each manifest entry's regime and datatype-map
request. The two RDFS cases are counted separately from simple entailment;
inherited results are reported separately as compatibility evidence under the selected
RDF 1.2 procedures. They do not claim complete RDF 1.1 coverage. The authored results currently have
zero unsupported cases, failures or execution errors. This does not make the
engine complete for arbitrary RDF/RDFS graphs.

RDF graph requests can use a checked RDFS countermodel under the same datatype
map: that model also satisfies the RDF semantic conditions and falsifies the
target. A positive RDFS proof cannot be promoted to an RDF proof. The harness
therefore uses only completed negative decisions from the shared checked
procedures, and never treats an unmatched positive search as non-entailment.

## Understanding a result

**Simple entailment** checks whether one consistent assignment to target blank
nodes makes the requested target graph match the source. Stronger RDF/RDFS
entailment can require additional semantic rules and datatype reasoning.

The tests keep these outcomes distinct:

| Outcome | Meaning |
| --- | --- |
| Positive proof | The engine has evidence that the source implies the target. |
| Negative proof | A countermodel satisfies the source while making the target false, proving that the source does not imply it. |
| Unsupported | The requested case lies outside the implemented procedure. There is no verdict. |
| Execution error | A storage read, cancellation, resource limit or other operation prevented completion. There is no verdict. |

Not finding a proof before a work limit is reached is never counted as a negative
proof. A negative answer needs its own justification; the supported countermodel
conditions are described in [Checked entailment decisions](rdfs-ground.md).

Structural rules, proposition construction and datatype-conflict checks share
one iterative positive-join evaluator. Regressions reject backend rows outside
their bound probes. Direct tests cover backtracking, consistent shared/repeated
variables, proof order, cumulative work, late EOF failures, cancellation and
cursor cleanup. A generated logical relation tests lazy reads and cursor bounds;
the separate persisted fixtures test database integration. Neither supplies a
large-dataset performance or peak-memory measurement.

## How the W3C cases run

The vendored draft suite is pinned to W3C `rdf-tests` revision
`7b5afb91857a9c282c03d2e45d3f76485797c901`. Every parsed file is checked against
its recorded SHA-256. The original manifests, `NotClassified` approval labels and
licenses are retained. These results do not imply W3C endorsement or completion
of all RDF 1.2 and inherited RDF 1.1 conformance requirements.

Simple cases use the simple matcher. The default-map RDFS partition runs source
and target-context preparation, the existing structural core, and consistent
whole-target matching. A target blank can bind an entire source triple term
while retaining the same binding in its proposition-membership assertion.
The `rdf:reifies` case uses the standard range axiom and the existing range rule.
Quoted contents are not promoted to assertions.

Expected answers grade the resulting proof; names and expected answers do not
select execution phases. This positive-proof path returns unsupported when it
cannot establish a target, rather than interpreting a missing proof as false.
Execution failures remain errors. Additional recognized or unrecognized datatype
requests are reported as unsupported before semantic execution.
The two default-map RDFS entries are `triple-terms-propositions` and `reifies-range`.

## How the authored cases run

The harness uses the 24 cases published with `rdf-reasoning` 2.17.7, fixture
revision 4. The original twenty cases are unchanged. It parses the source and target separately so equal-looking blank-node
labels in different graphs do not become the same node accidentally.

It first tries the checked source-fragment procedure against the original source.
Cases outside that fragment first try the ordinary-schema controller, which
checks exact initial scratch equality and completes the existing core executor
before matching the ordinary target projection. Its unsupported cases continue
through the existing source/context and simple-matching APIs. Positive triple-term witnesses use an explicit two-pass
construction/core schedule. That schedule supplies the covered positive proofs;
it is not a general stopping rule for negative answers.

Expected answers grade the observed results. They do not choose the reasoning
procedure or determine the returned answer. Unsupported cases, failures and
execution errors remain separate in the report.

## Compiled rule-program contracts

`compile_profile` returns a portable shared Datalog program, separate from the
engine's selected executable profiles. Consumer regressions check the program
against the shared `rdf-reasoning` and `datalog-structural-model` dependencies
resolved in [Cargo.lock](../Cargo.lock). They cover
recursive clock expressions, clock-dependent existential witnesses,
equality-sensitive termination analysis, and all ten
aggregate function/multiplicity combinations through JSON and Postcard.

Aggregate names are explicit: use `CountAll` or `CountDistinct`, for example;
unqualified JSON names such as `Count` are rejected. Termination certificates
and violations must identify law version 6 and the producing equality mode.
Old unlabelled evidence must be recomputed, not relabelled as current evidence.
The engine executes stratified Datalog over the triples of a graph through
`reasoning::RuleProgram`. A program with a feature that it does not have is refused by
name. Over a store of the caller, programs with calculated values, groups or created terms
are refused when they run; the complete engine runs them. See [ADR 0016](adr/0016-one-rule-program-form.md).

The shared dependency also provides JSON and XML helpers and a model for ordered
`Coalesce` expressions. These additions do not enable their execution in the
engine. The engine's default RDF
recognition map still contains only its three mandatory datatypes; encountered
JSON and integer literals remain opaque and preserve their original metadata and
lexical bytes. Using the helpers for additional recognition needs a separate
implemented semantic contract and conformance evidence.

The RDF and SHACL models share one resolved `rdf-structural-model` and
`iri-rfc3987` identity. Compile-fail regressions ensure that neither owned
nor borrowed absolute IRIs can bypass parsing through `Default`.

## CLI line-codec integration

The command uses published `rdf-line-codec` for N-Triples and N-Quads.
[Native-process tests](../tests/cli_line_codec.rs) exercise a stalled stdout
consumer, separate document scopes, blank graph names, nested directional
literals, version announcements and exact numeric lexical forms.
[Pipe regressions](../tests/cli_streams.rs) retain direct and buffered output,
output before stdin EOF, late failures and closed downstream pipes.
[Depth regressions](../tests/line_codec_contract.rs) preserve the existing
64-level configuration and terms deeper than the codec's former 32-level cap.
These are integration checks, separate from the shared codec's syntax suites.

The initial 0.0.2 codec integration's optimized macOS arm64 comparison used
Rust 1.99.1, the same shared-model
versions and a 64 MiB database cache. The
[baseline](https://github.com/legra-ai/inference-engine/commit/b4e59a3e1b1dfdf5890494ac8e0516636104d823)
and [candidate](https://github.com/legra-ai/inference-engine/commit/ca303d63b832a16ce6c13bed2f722548b23ce0d1)
read synthetic unique subjects and 1 KiB string values in the default graph,
using `rdfs-subclass`, `--emit asserted`, direct file output and `--quiet`.
Every output file had the same SHA-256 as its counterpart.

| Records | Input bytes | Baseline seconds | Shared codec seconds | Baseline peak MiB | Shared codec peak MiB |
| --- | --- | --- | --- | --- | --- |
| 5,000 | 5,317,780 | 0.724 | 0.906 | 28.88 | 28.97 |
| 100,000 | 106,577,780 | 8.812 | 9.352 | 91.97 | 91.66 |
| 200,000 | 213,377,780 | 20.634 | 20.224 | 92.23 | 92.16 |

Input, document and output budgets were 256 MiB. Scratch was limited to 1 GiB
for the two smaller inputs and 2 GiB for the largest. Peak resident memory was
measured with `/usr/bin/time -l`. Doubling the larger graph kept memory near
92 MiB after the cache filled. These single runs establish neither a general
speed advantage nor large-dataset qualification of the entailment controller;
they measure this CLI storage and serialization path.

## Testing a database adapter

The persisted fixtures use real Oxigraph/RocksDB storage. Five exercise the
read-only fragment; eight exercise [ordinary-schema decisions](rdfs-schema.md)
with separate, frozen source/target epochs and mutable isolated scratch. Two check
source consistency, including persisted metadata and streamed regular-file literal
payloads, and two check snapshot-bound graph inspection. Each check reopens the
database and reads only the selected graph. Facts in another named graph must not
change the answer. Adding a relevant source assertion or property declaration,
then deleting it, must change and restore the applicable result. Quad counts check that the read-only checker writes no facts and that the
schema controller changes only its owned scratch relation.

These fixtures have a small, explicitly bounded vocabulary. They exercise the
storage contract; they do not qualify an arbitrary production adapter or prove
performance on large datasets. Literal, metadata, cancellation, cursor and work
limit regressions test that failed operations cannot become successful verdicts.

## Reproducing the evidence

From a checkout using the pinned Rust toolchain:

```sh
cargo test --locked --test w3c_simple
cargo test --locked --test rdf12_authored -- --nocapture
cargo test --locked --features oxigraph-disk-tests --test schema_free_ground_disk --test ordinary_schema_disk --test rdfs_closure_disk
```

The disk-backed tests require a C++ toolchain and libclang. The crate includes
the original pinned manifests, fixture hashes and license notices. Both source
checkout tests and tests from the packaged crate run in the publication workflow.

## Remaining work

Complete RDFS support still needs broader consistency checking and a justified,
integrated entailment procedure outside the current fragment, including sufficient
construction of target-relevant terms. Further standard cases and storage-adapter
qualification must accompany that work. See [Current capabilities](alpha-scope.md)
for the available APIs and the development order.
