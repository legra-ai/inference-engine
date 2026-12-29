---
title: Datatype errors
description: What the tolerant closure of an inconsistent graph withholds, and what it keeps.
permalink: /design/datatype-errors/
parent: Design
nav_order: 9
grapharch:
  subject: urn:inference-engine:docs:datatype-errors-design
---
# Datatype errors

[ADR 0012](../adr/0012-datatype-errors.md) decides that the command computes a closure of a graph with datatype errors. This
page says exactly what that closure has. `Rdfs12Closure::run_tolerant` computes it.

## What is withheld

Some tuples are false in every interpretation that recognizes the map, whatever else the graph says. The closure does not
derive them. If one is asserted, the rules do not read it.

| Finding | Withheld | Kept |
| --- | --- | --- |
| `IllTypedLiteral`: the lexical form is outside the lexical space of its datatype. | Every typing of the literal by a mapped datatype, and by `rdfs:Literal` through one. | What the rules derive from the triples that contain the literal, such as the class of their subject, or a range that is an ordinary class. |
| `UncheckedLiteral`: the literal exceeds a size or representation bound of the interpreter. | As for an ill-typed literal. | As for an ill-typed literal. |
| `LiteralOutsideDatatype`: a rule types a literal by a mapped datatype that lacks its value. | That typing, and what follows from it. | The typings that follow from the literal's value. |
| `DatatypeAsValue`: a mapped datatype is typed as a value of a mapped datatype. | That typing if derived, and what follows from it. | Every other statement about the datatype. |
| `FalseDatatypeInclusion`: a mapped datatype is a subclass of one that lacks some of its values. | That inclusion if derived, and what follows from it. | Inclusions through ordinary classes: with `xsd:integer ⊑ C ⊑ xsd:byte`, an integer is still in `C`, and `C` in `xsd:byte`. |
| `EmptyValueIntersection`: a resource is in mapped datatypes without a common value. | Datatypes that would follow only because no value is left. | The typings themselves, and what the rules derive from each. |

A datatype used as a value covers the disjoint typings of `Rdf12SourceDiagnostic::DatatypeConflict` and
`SelectedDatatypeConflict` too: resources in disjoint datatypes are an `EmptyValueIntersection`.

For the last kind, no single typing is known to be the wrong one. Dropping one would be a guess, and dropping all would lose
facts that are probably right. Both stay. Value-space inclusion normally adds the datatypes that contain every value that a
resource can still have. Without a possible value that would be all of them. The closure therefore adds a datatype only if
some consistent subset of the typings entails it. For a consistent resource this is the ordinary rule.

An `UncheckedLiteral` is not evidence of an error, and a graph that has only such findings can be consistent. With `--strict`
an unchecked literal is still a failure, because the consistency of its graph is unknown.

Two more kinds of findings have rules of their own: an `EqualityConflict` between terms that cannot be equal, and an
`OwlViolation`, a match of an inconsistency rule. [ADR 0017](../adr/0017-owl2-rl-beyond-the-relational-core.md) decides about
both. An `OwlViolation` withholds nothing: the conclusion of its rule is `false` and no fact, and none of the facts that match
is known to be the wrong one.

## Properties

- **Equal for consistent graphs.** Without findings, the result is the closure of `run`.
- **No false tuple is derived** about one literal or two datatypes. A derived statement about an ordinary resource can be wrong
  if the asserted statements that support it are.
- **No order dependence.** The withheld tuples depend only on the map and on literal values, and the added datatypes grow with
  the typings. Every order of rules and rows reaches the same fixpoint.

## Findings

A sink receives findings one at a time, and the closure waits for it. It neither keeps nor caps them. Rules can derive a false
tuple in several ways, so a sink can receive it more than once. The command keys findings in its scratch storage and reports
each distinct one once.

The storage guard tests each derived tuple against the map. The test costs a comparison for most tuples, and one read for a
literal that a rule types by a datatype other than its own.

## How it is verified

- `tests/rdfs_closure_tolerant.rs` covers each kind of finding, asserted and derived, with what is withheld and what is kept.
- `tests/rdfs_closure_agreement.rs` compares 320 generated graphs. Consistent ones have equal closures and reports in both
  modes. Each inconsistent one has a finding.
- `tests/cli_rdfs.rs` runs the command in both modes, with more than 100 errors.
