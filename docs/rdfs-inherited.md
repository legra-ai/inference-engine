---
title: Results of the older W3C tests
permalink: /rdfs-inherited/
parent: Rust library
nav_order: 6
grapharch:
  subject: urn:inference-engine:docs:rdfs-inherited
---
# Results of the older W3C tests

The W3C made tests for the meaning of RDF 1.1. There are 48 active ones, and **all 48 pass**. The engine works with
RDF 1.2, so these results show that it handles these cases, not that it supports all of RDF 1.1 or RDF 1.2.

## How they run

The tests are the
[original files](https://github.com/w3c/rdf-tests/blob/7b5afb91857a9c282c03d2e45d3f76485797c901/rdf/rdf11/rdf-mt/manifest.ttl)
at one fixed revision. The development dependency [`rdfs-conformance`](https://crates.io/crates/rdfs-conformance) has them,
with a checksum for each file. Tests that the W3C has withdrawn do not run, and the newer `az-tests` are not included.

A test says which rules to use (simple, RDF or RDFS) and which datatypes count. Only that decides what the engine does.
The name of the test and the expected answer are only used afterwards, to check the result.

- **Simple** tests only match graphs.
- **RDF** tests use the [procedure for RDF](design/rdf-entailment.md), which can say yes and no.
- **RDFS** tests first use the procedures for [graphs with a schema](rdfs-schema.md) and for
  [simple graphs](rdfs-ground.md). If these cannot answer, the engine looks for a proof with the
  [context for the question](rdfs-context.md).
- If a test asks for more datatypes, their [values](numeric-datatypes.md) are compared.

If two procedures can answer, both do, and a difference is an error. A second run adds [everything that follows in
RDFS](adr/0009-rdfs-closure.md) to the data and looks for the answer there. It has the RDFS tests, and those where a graph
follows with fewer rules, because it then follows in RDFS too. These 35 tests give the same answers.

If the engine cannot answer, that counts as "not supported" and makes the run fail.

Some results need an explanation:

- **`xmlsch-02`**: an `xsd:int` must not have spaces around it. So `" 3 "^^xsd:int` has no value, and the data has a
  contradiction. `"3"^^xsd:int` is fine, and the other one does not follow from it.
- **`rdfs-entailment-test001`**: `"<"` is not valid XML, so it is a wrong `rdf:XMLLiteral`.
- **`horst-01-subPropertyOf-intensional`**: a property whose range is both a number and a text can never be used. Even
  so, it is not a subproperty of every other property.
- **`datatypes-non-well-formed-literal-1`**: this test does not turn on `xsd:integer`, so the wrong number in it is not
  checked, and there is no contradiction.

## Each result

"Inconsistency" asks whether the data has a contradiction. "Graph" asks whether one graph follows from another. The
"Approval" column has the status that the W3C gave to the test. It says nothing about this engine.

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

## Run them yourself

```sh
cargo test --locked --test rdfs_conformance --test rdfs_closure_conformance
```

Each test has a line of its own, and a table counts the results. If a result changes, or the number of tests, the run
fails. `tests/rdfs_inherited_page.rs` compares the table above with the tests in the crate.
