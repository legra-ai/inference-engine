---
title: Current capabilities
permalink: /alpha-scope/
nav_order: 4
grapharch:
  subject: urn:inference-engine:docs:alpha-scope
---
# What the engine can do

The engine computes the finite RDFS closure, and runs OWL 2 RL and rules of your own. It also
checks data. This page separates the features you
can use today from the work planned next.

This guide follows the repository's merged `main`. Packaged releases can lag
while CI builds; check the [published releases](https://github.com/legra-ai/inference-engine/releases)
for installable versions.

## Deriving facts in Rust

Consider these facts: every Dog is an Animal, and Fido is a Dog. A subclass rule
lets the engine add the conclusion that Fido is an Animal. The engine can also
follow chains of subclass relationships.

A **rule block** is a named set of rules; blocks combine by union. These execute
through the Rust storage-adapter API (`reasoning::RuleBlock`,
`reasoning::RuleSelection`, `entailment::Rdfs12Closure`) and the command line
(`--rules`):

| Rules | What it provides |
| --- | --- |
| `rdfs` | The finite RDFS closure: axioms, the `rdfs-core` clauses, datatypes and container properties, with checks for datatype errors. |
| `rdfs-subclass` | Subclass chains and inherited class membership: `rdfs9`, `rdfs11`. |
| `rdfs-owl-common` | The RDFS rules that OWL 2 RL repeats: domain, range, subproperty and subclass (`prp-dom`, `prp-rng`, `prp-spo1`, `scm-spo`, `cax-sco`, `scm-sco`). Needs `rdfs-subclass`. |
| `rdfs-core` | The fourteen shared RDF/RDFS structural clauses. Needs `rdfs-owl-common`. |
| `owl-relational` | The thirty-six OWL 2 RL clauses without lists or `owl:sameAs`: inverse, symmetric and transitive properties, equivalent classes and properties, `owl:hasValue`, `owl:someValuesFrom`, `owl:allValuesFrom` and the `scm-*` schema rules. With `rdfs` it also has the facts that OWL 2 RL states (`prp-ap`, `cls-thing`, `cls-nothing1`, `dt-type1`) and the datatype `rdf:PlainLiteral`. Needs `rdfs-owl-common`. |
| `owl-equality` | `owl:sameAs`, by itself and from functional and inverse functional properties, restrictions to at most one value and keys: what `eq-ref`, `eq-sym`, `eq-trans`, `eq-rep-*`, `prp-fp`, `prp-ifp`, `cls-maxc2`, `cls-maxqc3`, `cls-maxqc4` and `prp-key` derive, with a check for terms that cannot be equal (`eq-diff1`). Literals with the same value, such as `1` and `01`, are equal as well (`dt-eq`). |
| `owl-lists` | Seven OWL 2 RL rules about lists: property chains, intersections, unions and `owl:oneOf` (`prp-spo2`, `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`, `scm-uni`). Needs `rdfs-owl-common`. |
| `owl-consistency` | The sixteen OWL 2 RL rules that conclude `false`, all but the one about datatypes, which `rdfs` has. It derives nothing and reports facts that contradict each other: `eq-diff1`, `eq-diff2`, `eq-diff3`, `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-adp`, `prp-npa1`, `prp-npa2`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw`, `cax-adc`. |

Without `--rules` the command runs `rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`.
These are all 78 rules of OWL 2 RL, and `owl2-rl` is a name for them.
[OWL 2 RL](owl2-rl.md) has each rule, what exactly is claimed and the W3C test results. See [Equal terms](equal-terms.md) for what `owl-equality` does to the output, the
[command line](cli.md) for how blocks combine, and
[Rule sets](rdfs-subclass.md) for the exact execution contract of each block. A single block is
a restricted selection. `owl-horst` is refused.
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

Rust provides [the complete engine](library.md#run-the-complete-engine), the storage-adapter APIs and
profile inspection. Python and Node.js currently
provide profile inspection: they can show the rules and exclusions in a named
profile, but have no functions of their own that reason. All three use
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
unsupported selectors fail explicitly. For example, `owl-horst` does not silently
select a smaller rule set. The program of `owl2-rl` has no rules for lists and datatypes, which
need more than flat rules, and its exclusions name them. The command and the library run them. A missing native module is an error; no Python or
JavaScript replacement evaluator runs instead.

Python requires 3.11 or later; Node.js requires 22 or later. Published native
artifacts target Linux glibc x64/arm64, macOS arm64 and Windows x64. Python Linux
wheels require manylinux 2.28; npm Linux addons use the Ubuntu 24.04 glibc baseline.
Intel macOS and musl Linux are not currently release targets.

## Checking data against shapes

The command [checks data against SHACL shapes](cli.md#check-data-against-shapes), with `check` and in a
normal run, and so does the [library](library.md). They have the most common parts of SHACL Core: targets, one property as path, classes,
datatypes, counts, ranges, lengths, patterns and lists of allowed values. If a shape needs another
part, the run says which one, and uses none of the shapes.

[Rules in SHACL](cli.md#rules-in-shacl) run too, as SPARQL queries and as [triple rules](cli.md#triple-rules), in the order that SHACL gives
them. This is experimental, and 39 of the 49 W3C tests pass. The library also has a separate
[SHACL 1.2 scheduling controller](shacl12.md), which executes parts of a rule schedule that the caller
supplies. It keeps rules at the same order separate and repeats layers until they stop adding facts.
One original W3C same-order SPARQL fixture runs in a test adapter.

## Rules of your own

`--rules my-rules.srl` runs rules in the W3C language
[SPARQL 1.2 RL](sparql-rl.md), alone or together with RDFS and OWL 2 RL. This is experimental.
Rules with patterns, `NOT`, `FILTER`, `SET`, `GROUP` and `GROUND` run, and they can make new blank nodes and
triple terms. `IMPORTS` and [a few functions](sparql-rl.md#version-of-the-language) are refused.

## What comes next

The rules of RDFS and OWL 2 RL and those of your own run. The next steps are **the rest of the
[rules in SHACL 1.2](adr/0026-shacl-inference-rules.md#slices)** and of
[SHACL Core](adr/0025-shacl-validation.md#slices), then SPARQL in shapes. Completing RDFS includes broader consistency checking, sufficient
construction of terms needed by a query, and an integrated procedure for deciding
entailment beyond the current source fragment.

The [conformance guide](conformance.md) explains the current evidence and why
passing the authored examples does not establish full standards compliance.
