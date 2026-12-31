---
title: Supported profiles
description: Which parts and versions of RDF, RDFS, OWL, SHACL, SPARQL RL and Datalog inference-engine supports, and what is missing.
permalink: /profiles/
nav_order: 5
grapharch:
  subject: urn:inference-engine:docs:profiles
---
# Supported profiles

"Supports SHACL" can mean many things. The EKGF keeps a list of [conformance profiles](https://ekgf.org/conformance-profiles/), with an exact name
for each part and version of a standard. This page says for each one what inference-engine does with it.

- **Yes**: all of it, with the exceptions in the last column.
- **Partly**: a part is missing. If your data or rules need it, you get a message, and not a wrong answer.
- **Experimental**: it works, but the standard is new and details can still change.

Everything with "1.2" in its name is a draft of the W3C. This page describes the newest code, and a
[release](https://github.com/legra-ai/inference-engine/releases) follows soon after. [Conformance and testing](conformance.md) has all test results.

## RDF

| Profile | What the engine does | Support | Details |
| --- | --- | --- | --- |
| [`rdf12`](https://ekgf.org/conformance-profiles/rdf12/) | Works with | Yes | Triple terms and the direction of a text too. All files are read as RDF 1.2, which includes those of 1.1. |
| [`rdf12-turtle`](https://ekgf.org/conformance-profiles/rdf12-turtle/) | Reads and writes | Yes | Written with one fact on each line, without prefixes. |
| [`rdf12-trig`](https://ekgf.org/conformance-profiles/rdf12-trig/) | Reads and writes | Yes | Turtle with named graphs. |
| [`rdf12-n-triples`](https://ekgf.org/conformance-profiles/rdf12-n-triples/) | Reads and writes | Yes |  |
| [`rdf12-n-quads`](https://ekgf.org/conformance-profiles/rdf12-n-quads/) | Reads and writes | Yes | The default for output. |

## Formats

| Format | File | Media type | Reads | Writes | Codec |
| --- | --- | --- | --- | --- | --- |
| Turtle 1.1 and 1.2 | `.ttl` | `text/turtle` | ✓ | ✓ | [rdf-turtle-codec](https://github.com/legra-ai/rdf-turtle-codec) |
| TriG 1.1 and 1.2 | `.trig` | `application/trig` | ✓ | ✓ | [rdf-turtle-codec](https://github.com/legra-ai/rdf-turtle-codec) |
| N-Triples 1.1 and 1.2 | `.nt` | `application/n-triples` | ✓ | ✓ | [rdf-line-codec](https://github.com/legra-ai/rdf-line-codec) |
| N-Quads 1.1 and 1.2 | `.nq` | `application/n-quads` | ✓ | ✓ | [rdf-line-codec](https://github.com/legra-ai/rdf-line-codec) |
| SHACL shapes and rules | One of the four above | | ✓ | | |
| SPARQL 1.2 RL rules | `.srl` | | ✓ | | Part of [inference-engine](sparql-rl.md) |
| [Report, provenance and descriptions of the inputs](cli.md#metadata-about-the-run), in SHACL, PROV and DCAT | One of the four above | | | ✓ | |

- You can mix formats in one run, and [read from stdin or write to stdout](cli.md#read-files-or-stdin).
- Turtle and N-Triples have no named graphs. If the result has them, write TriG or N-Quads.
- The codecs run the W3C tests of their formats in their own repositories.
- In Rust, a set of rules can also be [stored as JSON or Postcard](conformance.md#rules-as-data).

Not supported yet: RDF/XML, JSON-LD, N3, compressed files and whole folders. Convert such data to one of the formats above first.

## RDFS

| Profile | What the engine does | Support | Details |
| --- | --- | --- | --- |
| [`rdfs12`](https://ekgf.org/conformance-profiles/rdfs12/) | Finds all facts that follow | Yes | [Three kinds of facts](cli.md#what-the-output-cannot-have) are left out, such as those about `rdf:_1`, `rdf:_2` and so on, which have no end. |
| [`rdf12-simple-entailment`](https://ekgf.org/conformance-profiles/rdf12-simple-entailment/) | Says whether a graph follows | Yes, in Rust | All 19 W3C tests pass. See [rule sets](rdfs-subclass.md). |
| [`rdf12-rdf-entailment`](https://ekgf.org/conformance-profiles/rdf12-rdf-entailment/) | Says whether a graph follows | Partly, in Rust | A complete yes or no for graphs [without triple terms](adr/0007-rdf-entailment-regime.md). The 8 W3C tests pass. |
| [`datatypes-rdf12`](https://ekgf.org/conformance-profiles/datatypes-rdf12/) | Knows the values | Yes | The three datatypes that RDF 1.2 requires. |
| [`datatypes-owl2-rl`](https://ekgf.org/conformance-profiles/datatypes-owl2-rl/) | Knows the values | Yes | All 32. The engine also knows the [other datatypes](numeric-datatypes.md) of XSD that RDF names, `rdf:JSON` and `rdf:XMLLiteral`. |

Rust programs can also ask whether a graph follows under RDFS. That works for [many graphs](rdfs-schema.md), and not yet for all.

## OWL

| Profile | What the engine does | Support | Details |
| --- | --- | --- | --- |
| [`owl2-rl-rdf-rules`](https://ekgf.org/conformance-profiles/owl2-rl-rdf-rules/) | Runs the rules | Yes | All [78 rules](owl2-rl.md). The rule that says that two values differ (`dt-diff`) is used for checks, and its facts are not written. |
| [`owl2-rl-rdf-rules-rdfs`](https://ekgf.org/conformance-profiles/owl2-rl-rdf-rules-rdfs/) | Runs the rules, with all of RDFS | Yes | The default, and what `--rules owl2-rl` runs. The same facts are left out as for RDFS. |

- 82 of the 98 checks in the W3C tests for OWL 2 RL pass. Nine others expect facts that no rule can find, and seven are
  [wrong themselves](owl2-rl.md#w3c-test-cases).
- [`owl2-rl`](https://ekgf.org/conformance-profiles/owl2-rl/) without "rules" is something else: which *ontologies* are allowed. The engine takes every
  ontology, and does not check that.
- OWL 2 DL, EL and QL are not supported as such. Rules still find a part of what follows.

## SHACL

| Profile | What the engine does | Support | Details |
| --- | --- | --- | --- |
| [`shacl10-core`](https://ekgf.org/conformance-profiles/shacl10-core/) | Checks data | Yes | 96 of 98 W3C tests pass. For [the other two](conformance.md#shacl-cases-without-the-expected-result) no answer is known to be right. |
| [`shacl12-core`](https://ekgf.org/conformance-profiles/shacl12-core/) | Checks data | Yes | All 174 W3C tests pass. Conformance is told as 1.2 defines it. For 1.0, add `--conformance-disallows any`. |
| [`shacl10-sparql`](https://ekgf.org/conformance-profiles/shacl10-sparql/) | Checks data | Partly | Queries cannot have [`GRAPH` and three functions](cli.md#sparql-in-shapes). Where 1.0 and 1.2 differ, the engine does what 1.2 says. |
| [`shacl12-sparql-validation`](https://ekgf.org/conformance-profiles/shacl12-sparql-validation/) | Checks data | Partly | The same. |
| [`shacl12-sparql-node-expr`](https://ekgf.org/conformance-profiles/shacl12-sparql-node-expr/) | Calculates | Partly | [Queries as expressions](cli.md#queries-as-expressions) work, but not inside another expression. |
| [`shacl12-node-expr`](https://ekgf.org/conformance-profiles/shacl12-node-expr/) | Calculates | Partly | [These expressions](cli.md#triple-rules) work. Others, such as `shnex:orderBy`, are refused. |
| [`shacl12-inference-rules`](https://ekgf.org/conformance-profiles/shacl12-inference-rules/) | Runs the rules | Experimental | All 48 W3C tests pass. Some [expressions and functions](cli.md#what-is-refused) are refused. |

Not supported: [`shacl12-sparql-functions`](https://ekgf.org/conformance-profiles/shacl12-sparql-functions/), [`shacl12-profiling`](https://ekgf.org/conformance-profiles/shacl12-profiling/),
[`shacl12-ui`](https://ekgf.org/conformance-profiles/shacl12-ui/), [`shacl12-compact-syntax`](https://ekgf.org/conformance-profiles/shacl12-compact-syntax/) and [`shacl10-js`](https://ekgf.org/conformance-profiles/shacl10-js/).
[`shacl10-af`](https://ekgf.org/conformance-profiles/shacl10-af/) is the older form of what 1.2 has in several documents, and is not a goal of its own.

## Rules of your own

| Profile | What the engine does | Support | Details |
| --- | --- | --- | --- |
| [`sparql12-rl`](https://ekgf.org/conformance-profiles/sparql12-rl/) | Runs the rules | Experimental | All 394 W3C tests pass. `IMPORTS` and [a few functions](sparql-rl.md#version-of-the-language) are missing. |
| [`sparql12-rl-well-formed`](https://ekgf.org/conformance-profiles/sparql12-rl-well-formed/) | Checks the rules | Yes | Rules that are not well-formed are refused. |
| [`sparql12-rl-stratified`](https://ekgf.org/conformance-profiles/sparql12-rl-stratified/) | Checks the rules | Yes | A circle through a `NOT` or a count is refused. |
| [`datalog-positive`](https://ekgf.org/conformance-profiles/datalog-positive/) | Runs the rules | Yes | Rules can use their own results. |
| [`datalog-stratified`](https://ekgf.org/conformance-profiles/datalog-stratified/) | Runs the rules | Yes | Also with `NOT`. |
| [`datalog-stratified-aggregates`](https://ekgf.org/conformance-profiles/datalog-stratified-aggregates/) | Runs the rules | Yes | Also with counts, sums and the like. |
| [`datalog-built-ins`](https://ekgf.org/conformance-profiles/datalog-built-ins/) | Runs the rules | Yes | The operators and functions of SPARQL, except [a few](sparql-rl.md#version-of-the-language). |

You write Datalog rules in [SPARQL 1.2 RL](sparql-rl.md), and they work on RDF facts. The
[classic notation](https://ekgf.org/conformance-profiles/datalog-classic-syntax/) with `:-` and facts with [more than two values](https://ekgf.org/conformance-profiles/datalog-n-ary/) are not supported.

## Other products

No [compatibility profile](https://ekgf.org/conformance-profiles/profiles/) is supported yet, such as the one for pySHACL.
