---
title: What a SHACL report says
permalink: /architecture/shacl-reports/
nav_order: 42
grapharch:
  subject: urn:inference-engine:docs:shacl-reports-design
---
# ADR 0028: What a SHACL report says

Status: Accepted. Implemented. Changes [ADR 0020](0020-statements-without-effect.md) and
[ADR 0025](0025-shacl-validation.md).

## Context

The conformance suites of the W3C and others compare whole reports. They showed where the report of
this engine was not the one of SHACL:

- A result with `sh:Info`, or with a severity of the user, left `sh:conforms` true. SHACL 1.0 has
  `false` with any result. SHACL 1.2 has a set of severities that count, which is `sh:Violation`,
  `sh:Warning` and `sh:Info` if nobody says otherwise.
- The engine's own remarks, such as "2 statements with `owl:hasSelf` are not used", were results with
  `sh:Info`. No shape had asked for them. They were also the reason for the first point: with the set of
  the standard, they would have made good data fail.
- A result of a query did not say which query, in `sh:sourceConstraint`.
- A result that SHACL counts several times was there once.
- Shapes were refused for terms that no shape of the check had.

## Decision

### Severities

`sh:conforms` is false if there is a result with one of the severities that count. Without a setting
these are `sh:Violation`, `sh:Warning` and `sh:Info`, as in SHACL 1.2. The report then has no
`sh:conformanceDisallows`, as the draft asks for it only with another set.

`--conformance-disallows`, and `Engine::conformance_disallows` in the library, give another set. `any` stands
for every severity, also for those that nobody knows before the run. The report then states the
five of SHACL, and the other ones that results had.

There is one set for a run. It decides about nested shapes, `sh:condition` and the conditions of rules, too.
So a rule runs for a node exactly if a validation with that set says that the node conforms.

**What is left of the difference from SHACL 1.0**: a result with `sh:Debug`, `sh:Trace` or a severity of the user
does not count without the setting. With `any` it does, as in SHACL 1.0.

### Exit status

| | Without the option | With `--conformance-disallows` |
| --- | --- | --- |
| `check` ends with 1 | if there is a violation | if `sh:conforms` is false |

A build that passes with warnings today goes on passing. Those who name the severities that they do
not accept get what they ask for. If `check` passes although `sh:conforms` is false, it says so in a
sentence on stderr. A normal run and `--strict` do not look at `sh:conforms`.

### Notes

What the engine has to say about its own check is a note, and no result:

```turtle
<report> a sh:ValidationReport ; sh:conforms true ;
  ekg-data-quality:note <note> .
<note> a ekg-data-quality:Note ;
  sh:sourceConstraintComponent ekg-data-quality:StatementWithoutEffect ;
  sh:focusNode ex:Parent ; sh:value owl:hasSelf ;
  sh:resultMessage "2 statements with owl:hasSelf are not used by the selected rules." .
```

- It is not a `sh:ValidationResult`, `sh:result` does not lead to it, and it has no severity. It never changes
  `sh:conforms` or an exit status.
- It is in the same graph and there by default, as nobody switches on what they do not know about.
  `--no-quality` leaves it out with the report.
- These are notes: statements that no rule uses, links that are not followed, constraint components and
  terms of SHACL without an effect, variables of a rule that have no value, and personal data in the
  metadata of the run ([ADR 0013](0013-run-metadata.md)). The last was a result with `sh:Warning`. It is about
  the run and not about the data, so perfect data did not conform. It has a line on stderr, also with `--quiet`.
- In the library it is a finding of the kind `WithoutEffect`, as before.

Contradictions and invalid literals that the rules find stay results: they are mistakes in the data. A run
that applies no such rules has exactly the report of SHACL: `--rules rdfs-core`, or
`Engine::rule_sets([])`.

### Results

**Each result is there as often as SHACL counts it, up to 1,000 times.** A finding of the library is still there
once, with `ShapeDetails::times`, and so is a line on stderr. The report repeats the result, with a name for
each, and writes one after the other, so memory does not grow with their number.

The number doubles with each level at which two shapes lead to the same nested one. After 40 levels it is
more than 10^12, which no disk has room for. So the report stops at 1,000, and a note with the focus node, path,
value, shape and component of the result says how often SHACL counts it. `ShapeDetails::times` always has that
number. It stops at the largest one that 64 bits have, and the note then says "at least".

**`sh:sourceConstraint` is the query** of a SPARQL constraint, or the value of `sh:expression`. For
`sh:nodeByExpression` it is the shape that the expression gives and the value does not conform to.

### Terms that are not used

A misspelled term can hide a mistake, so it has to be found. But an ontology can declare functions, types
of targets and shapes that nothing here uses. What happens depends on the term and on where it is:

| A term of the SHACL namespace | On a shape | On another node |
| --- | --- | --- |
| No version of SHACL has it | Refused | A note, if the node is read with the shapes |
| It says something about a shape, and is not supported yet, such as `sh:js` | Refused if the shape takes part, otherwise a note | Makes the node a shape |
| It belongs to something else, such as `sh:returnType` | A note | Nothing |
| It says nothing that changes a result, such as `sh:name` | Nothing | Nothing |

- **A shape takes part** if it has a target, or if one that takes part refers to it. The data can ask for a
  shape too, with `sh:shape`, and so can an expression, with `sh:nodeByExpression`: it then takes part as well. This is known only during the run, which then ends as with other shapes that
  cannot be used.
- An unknown term is refused on any shape. If `sh:targetClass` is misspelled, the shape has no target, and
  would look like one that nothing uses.
- Of an input or a file with shapes, only what belongs to shapes, rules and components is read as such, so that
  a large file of data costs nothing. If all terms of a node are misspelled, it is data like any other, and
  nobody hears of it.
- `sh:resultAnnotation` on a query that is used has a note: the results are right, and lack what the
  annotation would add.
- The parameters of a function or of a type of targets are no shapes, also if they look like one.

### Shapes that nobody describes

A shape can refer to an IRI about which the shapes graph has no statement at all. The name is misspelled, or it
is from a vocabulary that is not there. DASH does so: `dash:IncludedScript` has a property shape of the
vocabulary TOSH. One such statement is no reason to refuse all other shapes.

| Reference to such an IRI | What SHACL says | What happens |
| --- | --- | --- |
| `sh:property` | A value must be a property shape, which has a `sh:path` | A note. If a node has to be checked with the shape, the run ends with an error |
| `sh:node`, `sh:and`, `sh:or`, `sh:xone`, `sh:not`, `sh:qualifiedValueShape`, `sh:reifierShape`, `sh:someValue`, `sh:memberShape`, `sh:targetWhere`, `sh:condition` | It is a shape without constraints, to which every node conforms. With `sh:targetWhere` the shape is then for all nodes of the data, and `sh:condition` leaves out none | A note that says so, and that result |
| `sh:condition` of a rule | The same | The rules are refused, as before: the rule would infer facts about all its nodes |

- So nothing is checked in part without an error, and a result that SHACL defines stays as it is.
- The note and the error name the shape and the missing IRI, and the error also a node that
  needed it. Nodes are checked side by side, so it is not always the first one. If the graph imports an
  ontology of which nothing was loaded, and the IRI begins with its name, they name it as the likely reason.
- If anything is stated about the IRI, or if it is a blank node, a value of `sh:property` without `sh:path` is an
  error at once, as before. Nobody else can describe a blank node.
- It also stays an error at once if a shape has `sh:closed sh:ByTypes`. What that allows depends on the property
  shapes of all classes, so a result could be wrong for a node that never gets to the shape.
- If an expression switches the statement with `sh:property` off for some nodes, the error comes for the others and
  also for these. With plain `sh:deactivated true` there is neither an error nor a note.
- With `sh:qualifiedValueShapesDisjoint`, a missing property shape next to it is needed as well.
- The library without the engine has no notes, so there it is always an error.
- All statements of the input are read once more to see whether one is about the IRI, and only if there is such
  a reference.

## Alternatives

- **Notes as results with `sh:Debug`.** The default set does not count it. But they would still be results that
  no shape has, tests that compare reports would still fail, and `any` would count them.
- **Notes in a graph of their own.** People would have to know about it. A reader of SHACL skips
  a node that is not a result, so nothing is won.
- **`check` ends with 1 whenever `sh:conforms` is false.** Closer to other validators, but builds that pass
  with warnings would fail after an update.
- **An option for a report without repeated results.** Who wants each once can ask for distinct ones.

## Tests

- The W3C suites for severities, and each of the five and an own one with several sets, in the command and in the
  library.
- A nested shape and a condition of a rule with the same sets.
- 20,000 equal results, and 40 levels with two shapes each: 1,000 results and one note.
- A reference to a shape that nobody describes, for each property of the table, with and without a node that needs it.
- Data without a mistake conforms, whatever the metadata of the run holds.
- Functions, types of targets and unused shapes with `sh:js` next to shapes that work, and each way to use such a
  shape.

## Consequences

- Reports change for those who read notes as results: they look for `ekg-data-quality:Note`.
- `sh:conforms` is false for data that has only results with `sh:Info`.
- A condition of a rule with `sh:Info` now counts, so a rule can run for fewer nodes.
