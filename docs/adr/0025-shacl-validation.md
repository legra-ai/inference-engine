---
title: SHACL validation
permalink: /architecture/shacl-validation/
nav_order: 39
grapharch:
  subject: urn:inference-engine:docs:shacl-validation-design
---
# ADR 0025: SHACL validation

## Context

`inference-engine check` finds contradictions by the rules of RDFS and OWL 2 RL. It cannot tell that a person has no
name, because no rule of OWL says that a fact is missing. [SHACL](https://www.w3.org/TR/shacl12-core/), the W3C language for shapes
of data, does, and people who validate RDF expect it.

Validation has to work for graphs that do not fit in memory.

## Decision

**Validation is a part of this engine**, on its own store and joins. It follows SHACL 1.2, which contains SHACL 1.0.

### Which shapes are used

- **Shapes among the inputs are used**, with `check` and with a normal run, whichever file or named graph has them. Those of all
  graphs together are the shapes graph. The summary says how many there are.
- **An input is also data.** `--shapes` reads shapes that are not. If it is given, the shapes graph comes from these files alone, and shapes
  among the inputs are only data. So data that is not trusted cannot bring shapes or switch them off.
- **Nothing is loaded that was not given.** `owl:imports` and `sh:shapesGraph` are not followed, and
  [a note](0028-shacl-reports.md) says so.
- **Shapes are a reason to check.** `check` runs with rules that find no problems if it has shapes. Without any, it
  ends with status 2, as nothing was checked.

### What they are checked against

- **Shapes see what is stated, unless somebody asks for inferred facts.** Reasoning can hide the mistake that a shape looks for:
  by the range of `ex:owner`, a building that is entered as an owner becomes the person that the shape requires.
- The one inference that always counts is that of SHACL: an instance of a subclass is an instance of the class.
- **`--shapes-on inferred` adds all that the rules of the run infer.** Equal terms are then one node.
- **`sh:entailment` is obeyed or refused.** For RDFS or OWL 2 RL the run uses inferred facts and says so. It is refused if the rules of
  the run do not include that regime, or if the caller asked for stated facts. For SHACL rules,
  [ADR 0026](0026-shacl-inference-rules.md) decides. Any other regime is refused.
- **Each graph is validated by itself.** A class hierarchy in another graph of the data is not seen. One in the shapes graph is.

### All of the shapes or none

The shapes are read, checked and compiled as a whole. If one is not well-formed, refers to itself, or takes part and needs something
that the engine does not have, no shape is used. A report from some of them could be taken for all.

| Shapes from | `check` | A normal run |
| --- | --- | --- |
| `--shapes` | Status 2, before an output is opened | The same |
| The inputs | Status 2 | Writes its facts, does not validate, and has one `sh:Warning` that names the shape and the part |

Nothing is skipped in silence. A query or an expression that fails leaves no validation report. In a condition of a rule it ends the run.

### Evaluation

- **Shapes are passes over the store, not a loop over nodes.** No result, target set or answer of a shape is held in memory as a
  whole.
- **Results do not depend on workers or memory**, and are sorted. Where SPARQL allows any choice, as for `LIMIT` without a complete order,
  the engine always makes the same one.
- **Variables that SHACL gives a value have it everywhere in a query**, as if the value stood there.
- **Calculated values are no facts.** They are in no output and no count.
- **Patterns follow XPath 3.1**, to which SPARQL refers. Another syntax is refused, unless it can mean nothing else, and so
  are back-references, which have no bounded running time.

### Results

Results go into the one validation report of the run, after the findings of the rules. Each has what SHACL requires, and its
graph. If a shape has no message, the engine words one. `sh:detail` is there only on request, as it can multiply the report.
[ADR 0028](0028-shacl-reports.md) decides about severities and the exit status. `--strict` is about contradictions, and never ends on
a result of a shape.

### pyshacl-turbo

The engine follows the standard. Differences of pySHACL are a profile that others can select, too
([ADR 0029](0029-one-profile-switch.md)); `python-owlrl7-compatible` is the same for owlrl-turbo. pyshacl-turbo uses this engine
once its complete test suite passes, the reports are the same and none of its benchmarks gets slower. Its code is not copied.

## Alternatives

- **Use the validator of pyshacl-turbo.** It needs unpublished, modified copies of the Oxigraph crates, so a published crate cannot
  depend on it. It would also be a second engine, with the graph in memory.
- **Only use shapes from `--shapes`.** People would have to know the option, and a shapes file among the inputs would be ignored
  without a sign.
- **Check inferred facts by default.** Mistakes would be hidden without a sign.
- **Validate one node at a time.** It is simple, and good for a few nodes. For millions it is a random read for each, which
  [ADR 0015](0015-sorted-column-runs.md) avoids.

## Consequences

- One part of a report can contradict another: a building that is an owner is wrong for the shape and a person for the
  rules. Both are true of what they look at.
- The store has to keep the statements of the input apart from inferred facts and from representatives of equal terms until
  the validation.

[Design](../design/shacl-validation.md) explains how it works.
