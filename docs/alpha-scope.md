---
title: Current capabilities
permalink: /alpha-scope/
nav_order: 2
grapharch:
  subject: urn:inference-engine:docs:alpha-scope
---
# What the engine can do

The engine already runs selected RDF/RDFS inference rules in Rust. It is also the
starting point for a more complete reasoner. This page separates the features you
can use today from the work planned next.

This guide follows the repository's merged `main`. Packaged releases can lag
while CI builds; check the [published releases](https://github.com/legra-ai/inference-engine/releases)
for installable versions.

## Deriving facts in Rust

Consider these facts: every Dog is an Animal, and Fido is a Dog. A subclass rule
lets the engine add the conclusion that Fido is an Animal. The engine can also
follow chains of subclass relationships.

A **profile** is a named set of rules. These profiles currently execute through the
Rust storage-adapter API and the command line:

| Profile | What it provides |
| --- | --- |
| `rdfs-subclass` | Class membership inherited through subclasses, and subclass chains; shared rules `rdfs9` and `rdfs11`. |
| `rdfs-core` | Fourteen shared RDF/RDFS clauses, covering the supported structural consequences. |
| `rdfs-owl2-rl-relational-core` | Sixty flat clauses: those of RDFS and of OWL 2 RL that need no list, with `owl:sameAs`. Not OWL 2 RL. |
| `rdfs-owl2-rl-relational-core-without-owl-equality-rules` | The same fifty clauses without `owl:sameAs`. Not OWL 2 RL. |
| `rdfs` | The finite RDFS closure, with axioms, datatypes, container properties and reports of datatype errors. In Rust this is `entailment::Rdfs12Closure`. |

See [RDF/RDFS profiles](rdfs-subclass.md) for examples and the exact execution
contract of the rule profiles, which are restricted selections. Neither OWL profile is OWL 2 RL. Missing are the rules over `rdf:List`
(property chains, intersections, unions, keys, `owl:oneOf`, `owl:AllDisjoint…`),
cardinalities, datatypes and the inconsistency rules. The names `owl2-rl` and
`owl-horst` are refused.
[ADR 0009](adr/0009-rdfs-closure.md) states what the `rdfs` closure contains and
the conditions under which it is complete.

## Connecting a graph database

The Rust API works through storage adapters supplied by the application. An
adapter reads the selected graph, looks up matching facts and stores temporary
reasoning results. The engine uses asynchronous reads and explicit work limits
so it can process data without loading the entire graph into memory.

The lower-level Rust APIs also support parts of RDF 1.2 reasoning:

- Add the standard starting facts and inspect literal values for supported
  datatype problems. The [source-preparation controller](rdfs-source.md)
  coordinates these checks before conclusions are considered.
- Bring in vocabulary needed to answer a particular question, through the
  [target-context controller](rdfs-context.md).
- Construct and match RDF triple terms: triples used as terms inside another
  triple. Quoting a triple does not assert its contents. See
  [proposition construction](rdfs-targets.md).
- Prove or disprove entailment questions within an explicitly checked source
  fragment. Entailment asks whether the source facts imply the target graph.
  [Checked entailment decisions](rdfs-ground.md) documents that fragment,
  its negative-proof certificates and its limits.
- Decide ordinary-schema questions after a checked structural closure, through
  [RDFS decisions with schema](rdfs-schema.md), using isolated spilled scratch.
  This includes literal-free reification descriptions without asserting their
  described statements or forcing identity between describing resources, and
  checked absence of ground domain/range declarations within the admitted grammar.
  Generic membership is also distinguished from numbered container membership.
  Subclass paths are checked separately from class membership.
- Check consistency within that ordinary-schema grammar, including streamed
  object literals under the mandatory default datatype map. Recognized invalid
  literals retain a source diagnostic; unrecognized datatypes stay opaque.

Selected integer, decimal, float, double, int and `rdf:XMLLiteral` APIs compare
exact values and refute ordinary-projection targets in a checked countermodel.
The same selected APIs also type validated literals and detect supported
numeric/XMLLiteral/string contradictions and float/double/decimal/XMLLiteral
value-space disjointness. Source consistency
is decided only inside a separately checked grammar. See [numeric datatypes](numeric-datatypes.md);
the CLI recognizes every supported datatype, except those named with
`--ignore-datatype`.

These parts do not yet form a complete RDFS decision procedure. Their individual
contracts matter when integrating a database adapter.

## Rust, Python and Node.js

All three packages provide the same native [command-line tool](cli.md) for
file-to-RDF inference. The library interfaces below remain separate.

Rust provides execution and profile inspection. Python and Node.js currently
provide profile inspection: they can show the rules and exclusions in a named
profile, but do not yet expose the storage-adapter execution APIs. All three use
the same native Rust implementation and shared semantic dependencies.

For example, inspect the `rdfs-core` profile:

```rust
let profile = inference_engine::compile_profile("rdfs-core").expect("known profile");
assert_eq!(profile.program.rules.len(), 14);
```

```python
from inference_engine import compile_profile
profile = compile_profile("rdfs-core")
print(profile["exclusions"])
```

```javascript
const {compileProfile} = require('inference-engine');
console.log(compileProfile('rdfs-core').exclusions);
```

Other named profiles currently support compilation and inspection. Unknown or
unsupported selectors fail explicitly. For example, `owl2-rl` does not silently
select a smaller rule set. A missing native module is an error; no Python or
JavaScript replacement evaluator runs instead.

Python requires 3.11 or later; Node.js requires 22 or later. Published native
artifacts target Linux glibc x64/arm64, macOS arm64 and Windows x64. Python Linux
wheels require manylinux 2.28; npm Linux addons use the Ubuntu 24.04 glibc baseline.
Intel macOS and musl Linux are not currently release targets.

## SHACL work already available

A separate Rust-only [SHACL 1.2 scheduling controller](shacl12.md) executes parts
of a caller-supplied rule schedule. It keeps rules at the same order separate and
repeats layers until they stop adding facts. One original W3C same-order SPARQL
fixture runs in a test adapter.

This is partial support. A complete SHACL compiler, production backend integration
and Python/Node execution APIs remain to be built. Existing SHACL-AF compatibility
in consumers is a separate mode.

## What comes next

The development order is **RDFS 1.2, then OWL-RL, general Datalog and SHACL 1.2
reasoning**. Completing RDFS includes broader consistency checking, sufficient
construction of terms needed by a query, and an integrated procedure for deciding
entailment beyond the current source fragment.

The [conformance guide](conformance.md) explains the current evidence and why
passing the authored examples does not establish full standards compliance.
