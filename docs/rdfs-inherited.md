---
title: Inherited semantic test matrix
permalink: /rdfs-inherited/
parent: Rust library
nav_order: 6
grapharch:
  subject: urn:inference-engine:docs:rdfs-inherited
---
# Inherited semantic test matrix

The pinned W3C RDF 1.1 main semantic manifest supplies 48 active cases. Running the
selected procedures under the RDF 1.2 mandatory map and explicit integer, decimal,
float, double, int and XMLLiteral value requests currently gives **48 passes and no
unsupported cases**, with no
wrong verdicts or execution errors. Unsupported cases are not passes.

This is measured compatibility evidence for the selected RDF 1.2 procedures,
rather than a claim of full RDF 1.1 or RDF 1.2 conformance. The separate proposed
`az-tests` suite is outside this inventory.

## Provenance and execution

The [original manifest](https://github.com/w3c/rdf-tests/blob/7b5afb91857a9c282c03d2e45d3f76485797c901/rdf/rdf11/rdf-mt/manifest.ttl)
is pinned to revision `7b5afb91857a9c282c03d2e45d3f76485797c901`.
All 74 original files, including README and license, are verified by SHA-256.
Original approval labels and rescinded definitions are retained. Only active
`mf:entries` execute. Original CRLF bytes are preserved on every platform.

Each file uses its own retrieval IRI as the parsing base. Source and target
blank scopes remain independent. The original parser supplies RDF terms to the
existing engine APIs; this harness contains no replacement rule evaluator.

The requested regime and datatype map choose execution. Case names, approval
labels and expected answers are unavailable to the execution function. Expected
answers only grade its returned observation.

The default map recognizes strings, language strings and directional language
strings. A request for a subset of those mandatory types is compatible.
Explicitly unrecognized types must lie outside that mandatory map. Extra
recognition outside the implemented integer, decimal, float, double, int and
`rdf:XMLLiteral` value operations or disabling a mandatory datatype is unsupported. Numeric graph requests
can use the shared matcher with exact values from `xsd-datatypes`; RDFS requests
also use validated shared literal-typing clauses. RDF requests can be
refuted by the selected-value fragment countermodel. RDFS requests selecting
float, double, int or XMLLiteral use the shared typing, class and conflict clauses.
RDFS graph requests with a selected map first try the
[schema model](rdfs-schema.md) under that map. That model decides
`horst-01-subPropertyOf-intensional`: the disjoint `xsd:integer` and
`xsd:string` ranges leave `:p` with an empty extension, and the closure has no
`:p rdfs:subPropertyOf :q` path.
A graph request whose target contains an ill-typed selected literal has no model
under the requested map; when the source has a checked model, the target is
decided not entailed.
Selected numeric consistency has a separate checked model admission; supported
source contradictions are detected after source-only closure. A failed proof
search never establishes non-entailment.

Simple requests use the existing matcher. RDF requests under the default map use
the complete [RDF entailment procedure](adr/0007-rdf-entailment-regime.md): the
source closure towards the target is matched, and a failed match is a verified
canonical countermodel. RDFS proofs and RDFS countermodels are never used for RDF
requests. RDFS graph requests use the checked source/schema fragments, then context
preparation and positive matching where needed. Unresolved targets remain unsupported.

A Boolean `false` manifest result requests a consistency decision, rather than
a file. Complete admission to the ordinary-schema model with streamed object literals can prove
consistency; retained source-conflict evidence can prove inconsistency. Zero
supported diagnostics do not prove consistency. Runtime failures remain errors.

## Current gap groups

| Group | Cases | Meaning |
| --- | ---: | --- |
| Passing decisions | 48 | Existing APIs return the expected proof, checked negative decision or model-existence result. |

The literal-bearing consistency case is covered by complete source admission and
streamed literal validation. Its integer datatype is unrecognized under the default
map, so its numeric-looking lexical form is opaque. This does not establish a
complete RDFS decision procedure for arbitrary graphs.

The `xmlsch-02` cases select `xsd:int`, a type derived from `xsd:integer` whose
values are integer values. Its lexical space has no leading or trailing
whitespace and RDF applies no whitespace facet to lexical forms, so `" 3 "^^xsd:int`
is ill-typed: that source is inconsistent, and the consistent `"3"^^xsd:int`
source does not entail it. `rdfs-entailment-test001` selects `rdf:XMLLiteral`;
`"<"` is not self-contained XML content, so the source is inconsistent.

## Per-case results

“Inconsistency” asks whether the source entails an inconsistent graph. Approval
labels below are copied from the original manifest; they do not describe a new
approval or endorsement of this engine.

| Case | Regime | Approval | Query | Result |
| --- | --- | --- | --- | --- |
| `datatypes-intensional-xsd-integer-decimal-compatible` | RDFS | Approved | Inconsistency | Pass: consistent |
| `datatypes-non-well-formed-literal-1` | RDFS | Approved | Inconsistency | Pass: consistent |
| `datatypes-non-well-formed-literal-2` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `datatypes-semantic-equivalence-within-type-1` | RDF | Approved | Graph | Pass: entailed |
| `datatypes-semantic-equivalence-within-type-2` | RDF | Approved | Graph | Pass: entailed |
| `datatypes-semantic-equivalence-between-datatypes` | RDF | Approved | Graph | Pass: entailed |
| `datatypes-range-clash` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `datatypes-test008` | simple | Approved | Graph | Pass: entailed |
| `datatypes-test009` | simple | Approved | Graph | Pass: not entailed |
| `datatypes-test010` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `datatypes-plain-literal-and-xsd-string` | RDFS | Approved | Graph | Pass: entailed |
| `horst-01-subClassOf-intensional` | RDFS | Approved | Graph | Pass: not entailed |
| `horst-01-subPropertyOf-intensional` | RDFS | Approved | Graph | Pass: not entailed |
| `rdf-charmod-uris-test003` | RDF | Approved | Graph | Pass: not entailed |
| `rdf-charmod-uris-test004` | RDF | Approved | Graph | Pass: not entailed |
| `rdfms-seq-representation-test002` | RDFS | Approved | Graph | Pass: entailed |
| `rdfms-seq-representation-test003` | RDFS | Approved | Graph | Pass: entailed |
| `rdfms-seq-representation-test004` | RDFS | Approved | Graph | Pass: entailed |
| `rdfms-xmllang-test007a` | simple | Approved | Graph | Pass: not entailed |
| `rdfms-xmllang-test007b` | simple | Approved | Graph | Pass: not entailed |
| `rdfms-xmllang-test007c` | simple | Approved | Graph | Pass: not entailed |
| `rdfs-container-membership-superProperty-test001` | RDFS | Approved | Graph | Pass: not entailed |
| `rdfs-domain-and-range-intensionality-range` | RDFS | Approved | Graph | Pass: not entailed |
| `rdfs-domain-and-range-intensionality-domain` | RDFS | Approved | Graph | Pass: not entailed |
| `rdfs-entailment-test001` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `rdfs-entailment-test002` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `rdfs-no-cycles-in-subClassOf-test001` | RDFS | Approved | Graph | Pass: entailed |
| `rdfs-no-cycles-in-subPropertyOf-test001` | RDFS | Approved | Graph | Pass: entailed |
| `rdfs-subClassOf-a-Property-test001` | RDFS | Approved | Inconsistency | Pass: consistent |
| `rdfs-subPropertyOf-semantics-test001` | RDFS | Approved | Graph | Pass: entailed |
| `statement-entailment-test001` | RDF | Approved | Graph | Pass: not entailed |
| `statement-entailment-test002` | RDF | Approved | Graph | Pass: not entailed |
| `statement-entailment-test003` | RDFS | Approved | Graph | Pass: not entailed |
| `statement-entailment-test004` | RDF | Approved | Graph | Pass: not entailed |
| `tex-01-language-tag-case-1` | RDF | Approved | Graph | Pass: entailed |
| `tex-01-language-tag-case-2` | RDF | Approved | Graph | Pass: entailed |
| `xmlsch-02-whitespace-facet-1` | RDFS | Approved | Graph | Pass: not entailed |
| `xmlsch-02-whitespace-facet-2` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `xmlsch-02-whitespace-facet-4` | RDFS | Approved | Inconsistency | Pass: inconsistent |
| `literal-type` | RDF | NotClassified | Graph | Pass: entailed |
| `float-zero` | RDF | NotClassified | Graph | Pass: not entailed |
| `float-round-different` | RDF | NotClassified | Graph | Pass: not entailed |
| `float-round-same` | RDF | NotClassified | Graph | Pass: entailed |
| `float-infinity` | RDF | NotClassified | Graph | Pass: entailed |
| `double-zero` | RDF | NotClassified | Graph | Pass: not entailed |
| `double-round-different` | RDF | NotClassified | Graph | Pass: not entailed |
| `double-round-same` | RDF | NotClassified | Graph | Pass: entailed |
| `double-infinity` | RDF | NotClassified | Graph | Pass: entailed |

The manifest contains 39 Approved and nine NotClassified active entries. Every
NotClassified entry in this snapshot requests an additional datatype map; all
nine now receive the expected decision. The serialized baseline retains each original approval
IRI, requested map, expected answer and observed status.

## Reproducing the matrix

```sh
cargo test --locked --test w3c_simple inherited_semantic_suite_is_packaged_for_execution -- --nocapture
```

The same tests and original licensed fixtures ship in the crate. CI runs source
and extracted-package tests. A typed baseline comparison records changes to the
measured matrix; updating that baseline requires qualifying the changed decisions.
