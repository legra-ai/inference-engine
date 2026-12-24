---
title: SHACL validation
permalink: /architecture/shacl-validation/
nav_order: 39
grapharch:
  subject: urn:inference-engine:docs:shacl-validation-design
---
# ADR 0025: SHACL validation

Status: Proposed. Not implemented.

## Context

`inference-engine check` finds contradictions by the rules of RDFS and OWL 2 RL. It cannot
tell that a person has no name, because no rule of OWL says that a fact is missing. SHACL
does, and people who validate RDF expect it.

The engine is also to become the core of pyshacl-turbo, whose own validator is written for
modified copies of the Oxigraph crates and holds its graphs in memory. So validation is a part
of this engine, on its own store and joins, and not a second engine next to it.

This decision covers all of SHACL that is planned, so that no part has to be built twice. It
follows SHACL 1.2 ([Core draft of 17 December 2026](https://www.w3.org/TR/shacl12-core/)),
which contains SHACL 1.0. The draft still changes, so each slice starts by reading it again.

## Decision

### On the command line

```sh
inference-engine check data.ttl --shapes shapes.ttl
```

`--shapes FILE` can be repeated, and all files together are one shapes graph. It works with
`check` and with a normal run, which then writes its facts as before. Results go into the one
validation report that a run already has, after the findings of the rules.

`--shapes` counts as a check. So `--rules rdfs-core --shapes shapes.ttl` is accepted, and so is
`check` with it.

The shapes graph comes from these files alone. Shapes among the data are data. `sh:shapesGraph`
in the data and `owl:imports` in the shapes are not followed, as the engine loads nothing that
it was not given. The report says so, with severity `sh:Info`.

### What the shapes are checked against

`--shapes-on` selects it:

| Value | The data graph |
| --- | --- |
| `stated`, the default | The statements of the input. |
| `inferred` | The same, and all that the selected rules infer. |

**Reasoning can hide the mistake that a shape looks for.** Say `ex:owner` has the range
`ex:Person`, a shape requires `sh:class ex:Person` for its values, and somebody enters a
building as an owner. By the rule for ranges, the building is a person, and the shape finds
nothing. With `stated` it does. Equal terms are similar: `owl:sameAs` can turn two values into
one, and `sh:maxCount 1` then holds.

The other way round, `inferred` is right for shapes that are written for complete data, such as
one that requires a grandparent which only a rule derives.

`stated` is also what SHACL says: it uses no inference, except that an instance of a subclass
is an instance of the class. That applies with both values.

If the shapes graph has `sh:entailment` for RDFS or OWL 2 RL, SHACL requires that inference. The
run then uses `inferred` and says so. It is refused if the selected rules do not include that
regime, or if `--shapes-on stated` was given. Any other regime is refused.

### Each graph by itself

The default graph and each named graph are validated separately, like everything else in the
engine. A class hierarchy in another graph is not seen. Turtle files all go to the default graph,
so an ontology given as a second input is used.

### All of the shapes graph or nothing

The shapes are read, checked and compiled before the run opens an output, as rule files are. The
command ends with status 2, and names the shape and the part, for

- a shapes graph that is not well-formed;
- a construct that the engine does not have yet;
- a shape that refers to itself, directly or through others, for which SHACL defines no result;
- a `sh:pattern` that needs a back-reference, which has no bounded running time.

Nothing is skipped in silence. Deactivated shapes are left out, as SHACL says.

### Shapes become passes over the store

The evaluation goes shape by shape, not node by node:

1. **Targets** give a sorted run of focus nodes, without duplicates.
2. **Paths** join it with the facts to a run of (focus node, value). `*` and `+` run to a
   fixpoint, as rules do.
3. **Constraints** are passes over that run. Counts and `sh:closed` group by focus node.
   `sh:class`, `sh:in` and pairs of properties are joins. What depends on a term alone, such as
   its datatype, length, range or pattern, is decided once for each distinct term.
4. **Shapes in shapes** (`sh:node`, `sh:not`, `sh:and`, `sh:or`, `sh:xone`, qualified shapes) are
   evaluated first, for all nodes that need them together. Their answer is a run of the nodes
   that conform.

Runs, workers, memory and spilling are those of
[ADR 0015](0015-sorted-column-runs.md). No result, target set or shape answer is held in memory
as a whole. The number of pairs of a `*` path can grow with the square of the graph; the limits of
a run apply to it.

`sh:pattern` uses an engine whose time grows linearly with the text.

### Results

A result has what SHACL requires: focus node, path, value, source shape, constraint component,
severity and the messages of the shape. If the shape has none, the engine words one. The graph is
in `dcterms:source`, as for other findings. `sh:detail` is added for nested shapes only on
request, as it can multiply the report.

Kinds of the rules stay a closed list. Results of shapes are a second sort of finding, whose
words come from the shapes graph. The library ([ADR 0024](0024-the-engine-as-a-library.md)) hands
them out in the same way.

| Severity of the shape | `sh:conforms` | Exit status of `check` |
| --- | --- | --- |
| `sh:Violation`, the default | `false` | 1 |
| `sh:Warning` | `false` | 0 |
| `sh:Info` and all others | not changed | 0 |

This is what [ADR 0019](0019-check-command.md) and [ADR 0020](0020-statements-without-effect.md)
have, and the report states it with `sh:conformanceDisallows`. As SHACL 1.2 requires, the same set
decides whether a nested shape conforms. A reader of SHACL 1.0 who expects any result to fail has
to know this; the guide says it.

Results are sorted, and do not depend on workers or memory. The first problems on stderr include
them, and personal data is withheld there as before. `--strict` is about contradictions and does
not change: it ends on none of these results.

### Slices

| Slice | What it adds |
| --- | --- |
| 1 | The options, reading and checking shapes, targets by node, class and property, one property as path; class, datatype, node kind, counts, ranges, lengths, pattern, `sh:in`, `sh:hasValue` |
| 2 | The rest of SHACL 1.0 Core: all paths, languages, pairs of properties, `sh:closed`, logic, nested and qualified shapes, `--shapes-on inferred`, `sh:entailment` |
| 3 | What SHACL 1.2 Core adds: `sh:targetWhere`, `sh:condition`, lists, `sh:subsetOf`, `sh:someValue`, reifiers, `sh:rootClass`, `sh:uniqueValuesFor`, closing by types |
| 4 | SPARQL constraints and components. They need `FILTER`, `SET` and `GROUP` of [ADR 0023](0023-running-sparql-rl-rules.md), and an evaluator for `SELECT` on top |
| 5 | Node expressions, and SHACL Inference Rules before validation, with the controller that the library has |
| 6 | pyshacl-turbo uses the engine |

Each slice is released when it is ready. Until slice 2 is done, the documentation does not call this
a SHACL validator.

### pyshacl-turbo

pySHACL differs from the standard in some places, and pyshacl-turbo reproduces these exactly. This
engine follows the standard. The differences become a profile that only pyshacl-turbo selects, as
`python-owlrl7-compatible` is planned for owlrl-turbo.

pyshacl-turbo switches when three things hold: its complete test suite passes, the reports are the
same, and none of its benchmarks gets slower. Until then its validator stays, and serves here as a
reference. Its code is not copied: it is built around one node at a time and types of Oxigraph.

## Tests

- The W3C suites for SHACL 1.0 and 1.2, unmodified. Every case passes, or is on a list with the slice
  that brings it. A case that is on the list and passes fails the test.
- Random graphs and shapes, against a plain evaluation that follows the text of the standard node
  by node.
- The shapes of pyshacl-turbo's benchmarks, DCAT-AP included, have the same results as
  pyshacl-turbo, apart from the wording of messages and known differences.
- The same results with 1 worker and many, and with 1 MiB of memory and much.
- The example with the building: a result with `stated`, none with `inferred`.
- Every refused construct ends with status 2 before anything is written.
- `check` and a normal run have the same results.

## Alternatives

- **Use the validator of pyshacl-turbo.** It needs unpublished, modified copies of Oxigraph crates, so
  a published crate cannot depend on it. It would also be a second engine, with a copy of the
  graph in memory.
- **Check inferred facts by default.** Mistakes would be hidden without a sign, as shown above.
- **Validate one node at a time.** Simple, and good for a few nodes. For millions it is a random
  read for each, which is what ADR 0015 did away with.

## Consequences

- One command finds missing data and contradictions, and writes one report.
- A run with `--shapes` can have results in one part that the other part contradicts: a building that is
  an owner is wrong for the shape and a person for the rules. Both are true of what they look at.
- The store has to keep the statements of the input apart from inferred facts and from
  representatives of equal terms, up to the validation.
