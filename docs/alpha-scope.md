---
title: Current capabilities
permalink: /alpha-scope/
nav_order: 4
grapharch:
  subject: urn:inference-engine:docs:alpha-scope
---
# What the engine can do

The engine works out what follows from your data with the rules of RDFS and OWL 2 RL, and with rules
of your own. It also checks data. This page says what you can use today, and what comes next.
[Supported profiles](profiles.md) has the same by standard and version.

It describes the newest code. A release follows soon after, so the
[latest release](https://github.com/legra-ai/inference-engine/releases) can be a little behind.

## Finding new facts

Say that every dog is an animal, and that Fido is a dog. Then the engine adds that Fido is an animal.

The rules come in sets. Choose them with `--rules` on the command line, or with
`reasoning::RuleBlock` and `reasoning::RuleSelection` in Rust. You can combine them.

| Rules | What it provides |
| --- | --- |
| `rdfs` | Everything that RDFS says follows from your data: the rules of `rdfs-core`, the facts that RDFS always states, datatypes and container properties. Checks for datatype errors. |
| `rdfs-subclass` | Subclasses only: a member of a class is also a member of the classes above it (`rdfs9`, `rdfs11`). |
| `rdfs-owl-common` | The RDFS rules that OWL 2 RL repeats: domain, range, subproperty and subclass (`prp-dom`, `prp-rng`, `prp-spo1`, `scm-spo`, `cax-sco`, `scm-sco`). Needs `rdfs-subclass`. |
| `rdfs-core` | Fourteen rules of RDF and RDFS, without datatypes. Needs `rdfs-owl-common`. |
| `owl-relational` | Thirty-six OWL 2 RL rules, those without lists or `owl:sameAs`: inverse, symmetric and transitive properties, equivalent classes and properties, `owl:hasValue`, `owl:someValuesFrom`, `owl:allValuesFrom` and the `scm-*` schema rules. With `rdfs` it also has the facts that OWL 2 RL always states (`prp-ap`, `cls-thing`, `cls-nothing1`, `dt-type1`) and the datatype `rdf:PlainLiteral`. Needs `rdfs-owl-common`. |
| `owl-equality` | `owl:sameAs`, by itself and from functional and inverse functional properties, restrictions to at most one value and keys: what `eq-ref`, `eq-sym`, `eq-trans`, `eq-rep-*`, `prp-fp`, `prp-ifp`, `cls-maxc2`, `cls-maxqc3`, `cls-maxqc4` and `prp-key` derive, with a check for terms that cannot be equal (`eq-diff1`). Literals with the same value, such as `1` and `01`, are equal as well (`dt-eq`). |
| `owl-lists` | Seven OWL 2 RL rules about lists: property chains, intersections, unions and `owl:oneOf` (`prp-spo2`, `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`, `scm-uni`). Needs `rdfs-owl-common`. |
| `owl-consistency` | The sixteen OWL 2 RL rules that find facts that contradict each other. It reports them and adds no facts. One more rule, about datatypes, is in `rdfs`: `eq-diff1`, `eq-diff2`, `eq-diff3`, `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-adp`, `prp-npa1`, `prp-npa2`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw`, `cax-adc`. |

Without `--rules` the command runs `rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`.
These are all 78 rules of OWL 2 RL, and `owl2-rl` is a name for them. There is no `owl-horst`.

- [OWL 2 RL](owl2-rl.md) lists each rule, what the rules do not find, and the W3C test results.
- [Equal terms](equal-terms.md) shows what `owl-equality` does to the output.
- [Command line](cli.md#select-rules) explains how to combine sets.
- [Rule sets](rdfs-subclass.md) has the details for developers.
- [RDFS closure](design/rdfs-closure.md) says exactly what `rdfs` gives, and when that is complete.

## Using your own database

The Rust library can work directly on the storage of your application. You write an adapter that
reads a graph, looks up facts and stores temporary results. The engine does not need the whole graph
in memory, and you can limit how much work it does.

The library also has parts that answer a question about a graph, instead of adding facts to it:

- [Source preparation](rdfs-source.md) adds the facts that the standard always states, and finds
  values that are wrong for their datatype.
- [Context for a question](rdfs-context.md) adds only the standard vocabulary that a question needs.
- [Triple terms in a question](rdfs-targets.md) handles triples that are used as terms in other triples. Quoting a
  triple does not say that it is true.
- [Does one graph follow from another?](rdfs-ground.md) answers with yes or no, for graphs with
  simple content.
- [Graphs with a schema](rdfs-schema.md) also handles subclasses, subproperties, domains and
  ranges. It can also tell that a graph has no contradictions.
- [Values of datatypes](numeric-datatypes.md) knows that `1` and `1.0` are the same number, and that
  a value cannot be both a text and a number.

Each of them says so when it cannot answer. Together they do not yet answer every question about
every RDFS graph, so read the page of a part before you use it.

The command knows all supported datatypes, except those you name with `--ignore-datatype`.

## Rust, Python and Node.js

All three packages have the same [command](cli.md).

In Rust you can also call [the complete engine](library.md#run-the-complete-engine) from your code, or
use it on your own storage. Python and Node.js have only one function so far, which shows the rules in
a rule set and what it leaves out. To add facts from Python or Node.js,
[run the command](guides/python-and-node.md).

For example, to see what is in `rdfs-core`:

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

A name that it does not know is an error. For `owl2-rl` this function leaves out the rules for lists and
datatypes, and says so. The command and the Rust library do run them.

You need Python 3.11 or later, or Node.js 22 or later. The packages work on Linux with glibc (x64 and
arm64), macOS on Apple silicon and Windows x64. For Linux, Python needs manylinux 2.28 and Node.js
needs the glibc of Ubuntu 24.04. There are no packages for Macs with Intel or for Linux with musl.

## Checking data against shapes

The command [checks data against SHACL shapes](cli.md#check-data-against-shapes), with `check` and in a
normal run, and so does the [library](library.md). They have all of SHACL Core 1.0, what the draft of SHACL Core 1.2 adds, and
[constraints in SPARQL](cli.md#sparql-in-shapes) with most of what a query can have. If a shape needs another
part, the run says which one, and uses none of the shapes.

[Rules in SHACL](cli.md#rules-in-shacl) run too, as SPARQL queries and as [triple rules](cli.md#triple-rules), in the order that SHACL gives
them. This is experimental, and all 48 W3C tests pass. The library also has a separate
[controller for SHACL rules](shacl12.md), for developers who run them on their own database.

## Rules of your own

`--rules my-rules.srl` runs rules in the W3C language
[SPARQL 1.2 RL](sparql-rl.md), alone or together with RDFS and OWL 2 RL. This is experimental.
Rules with patterns, `NOT`, `FILTER`, `SET`, `GROUP` and `GROUND` run, and they can make new blank nodes and
triple terms. `IMPORTS` and [a few functions](sparql-rl.md#version-of-the-language) are refused.

## What comes next

The rules of RDFS and OWL 2 RL and those of your own run. The next steps are **the rest of the
rules in SHACL 1.2**, such as node expressions with `shnex:orderBy`, which are
[refused](cli.md#what-is-refused) so far, and functions that a shapes graph declares. For the Rust
library, the next step is to answer more questions about RDFS graphs.

[Conformance and testing](conformance.md) has the test results, and says what they do not prove.
