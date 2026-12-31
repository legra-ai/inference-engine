---
title: SHACL validation
description: How shapes become passes over the store, how queries and expressions run in them, and what is in a report.
permalink: /design/shacl-validation/
parent: Design
nav_order: 19
grapharch:
  subject: urn:inference-engine:docs:shacl-validation
---
# How shapes are checked

[ADR 0025](../adr/0025-shacl-validation.md) has the rules for validation and [ADR 0028](../adr/0028-shacl-reports.md) those for
reports. [Command line](../cli.md#check-data-against-shapes) lists what shapes can have, with examples. This page
explains how the engine evaluates them, and what happens in rare cases.

## Passes over the store

The evaluation goes shape by shape, not node by node:

1. **Targets** give a sorted run of focus nodes, without duplicates.
2. **Paths** join it with the facts to a run of (focus node, value). `*` and `+` run to a fixpoint, as rules do.
3. **Constraints** are passes over that run. Counts and `sh:closed` group by focus node. `sh:class`, `sh:in` and pairs of
   properties are joins. What depends on a term alone, such as its datatype, length, range or pattern, is decided once for each
   distinct term.
4. **Shapes in shapes** (`sh:node`, `sh:not`, `sh:and`, `sh:or`, `sh:xone`, qualified shapes) are evaluated first, for all
   nodes that need them together. Their answer is a run of the nodes that conform.

Runs, workers, memory and spilling are those of [ADR 0015](../adr/0015-sorted-column-runs.md). The number of pairs of a `*` path
can grow with the square of the graph; the limits of a run apply to it. A run whose inputs have no shapes does no work
for validation.

**Conditions come first.** `sh:condition` and `sh:targetWhere` name shapes that decide which nodes another shape is for. They have
to be known before that shape gets its focus nodes, so they are a pass of their own, for all nodes together. A condition can have
conditions, and each level is one more pass within the one before; more than 64 levels are refused. `sh:targetWhere` is about every
node of the graph. If its shape needs a class or a value for a property, only the nodes with one are looked at.

**Nodes are compared by a hash of their values.** For `sh:uniqueValuesFor` all values of a node are sorted and hashed, and
nodes with the same hash are found by one more sort. So a node can have any number of values.

**With inferred facts**, equal terms are one node, their representative. The axioms that hold in every graph are left out
unless the output has them, as a shape for all properties is not about `rdf:type`.

## Patterns

`sh:pattern` uses an engine whose time grows linearly with the text. The module `xpath_pattern` reads the syntax of XPath 3.1
and refuses everything else, such as `a++`, since a pattern of another language can silently mean something else. What XPath does not have,
but what can mean nothing else, is accepted with an option that the engine turns on: a backslash before punctuation that needs none, such
as `\/`, and a `]` or `}` that closes nothing. The module is usable [by itself](../library.md#match-text). For others it can also do
back-references, with the feature `xpath-back-references` and a limit on the steps. The engine refuses them.

## Queries run once for all focus nodes

SHACL defines the results of a SPARQL constraint by one evaluation for each focus node. The engine evaluates the query once, for all
of them together. The nodes, or the pairs of a node and a value, are the rows that the query starts with, and each solution has
the number of its row beside the values of its variables. So a million nodes are one join, and not a million queries. `OPTIONAL`, `UNION`, `EXISTS`,
`MINUS` and paths are joins of sorted runs, as in the rest of the engine, so solutions go to disk like facts do. An `ASK` query gives the
rows that are good, and the others are results. Results with the same node, path, value and message are one row, with the number of times.

- **Values from outside go into every part.** `$this` and the other pre-bound variables have their value in each pattern, path,
  expression and template, also inside `EXISTS` and in a `SELECT` that does not project them. This is not the same as one `VALUES`
  at the start of the query. It is more than the draft of
  [SHACL 1.2 SPARQL Extensions](https://www.w3.org/TR/2026/WD-shacl12-sparql-20261119/) says, which joins the values with each
  basic graph pattern and each path. SPARQL has no such pattern in a group that starts with `VALUES` or a `SELECT` (SPARQL 1.2,
  18.3.2.9). So a `FILTER` there would have no value for a parameter, its error would drop the solution, and a shape would pass
  data that it was written to find. Here a parameter gives the same solutions as the same constant in its place. That also decides
  about `HAVING`: without `GROUP BY` there is one group, also for a node without matches. Values are not joined anywhere, so
  there are as many solutions as without them.
- **Whether the draft means this is an open question to its working group.** It defines pre-binding with a function that replaces "each occurrence Y of a
  Basic Graph Pattern, Property Path Expression, Graph(Var, pattern)" by a join with the values. By that text, a `FILTER` outside of a
  `SELECT` that does not return the variable has no value for it. pySHACL refuses such a query. The engine has one behavior for every
  [profile](../adr/0029-one-profile-switch.md) until there is an answer.
- **A `FILTER` is tested as soon as each of its variables has a value**, so the patterns after it are read only for the solutions
  that are left. SPARQL tests it at the end of its group, and the solutions are the same: a value stays as it is in all later steps.
  A filter waits if `OPTIONAL`, `UNION` or a failing `BIND` can leave one of its variables without a value, and it never leaves its
  group. One with `EXISTS` is tested at the end, as it is more work.
- **`DISTINCT`, `LIMIT`, `OFFSET`, `ORDER BY` and aggregates count for each focus node**, also in a `SELECT` inside of the query. An
  aggregate without `GROUP BY` has a solution for a focus node without matches too: `COUNT` is 0 there.
- **All terms have one order.** SPARQL leaves open how some terms are ordered. The engine always takes no value, blank nodes, IRIs,
  numbers, strings, booleans, dates and times, durations, other literals, and then triple terms. Equal values such as `1` and
  `1.0` go by their text.
- **`LIMIT` leaves the same solutions each time.** Where `ORDER BY` does not decide, or is missing, the terms of the solutions decide,
  in that order. The same goes for `SAMPLE`, which takes the first value, and for `GROUP_CONCAT`. SPARQL allows any choice here, so
  other engines can give other solutions. One case stays open: a blank node that a rule made can have another label in the next run,
  and with it another place.
- **Terms that a query makes** get an identifier, so that a report can show them. They are in no statement, and no count and no output
  of facts has them.
- **What the engine cannot evaluate is refused before the run**, with the construct and its line and column. A query can use
  about 30 variables together.

**A query can fail.** SHACL lets a solution say so with `?failure`. The run then has no validation report, as with shapes that cannot
be used. In a condition of a rule it ends the run, since facts depend on the answer.

**A constraint component can have no effect.** SHACL wants a component to be ignored if the shape has no value for a parameter that is
required, or if the component has no query for that kind of shape. The report then has a note about it.

## Values that a shape calculates

`sh:values` and `sh:defaultValue` add to the values of a property shape. Their expressions have the translation that
[rules](shacl-rules.md#targets-conditions-and-expressions) use, so both know the same ones. Only the limits on size differ: a query has at
most 30 variables, and a rule can have more. Each expression becomes queries that run once for all focus nodes of the shape, before
the shape is checked. A default runs only for the nodes without a value. What an expression gives is no fact, and an expression that
fails for a node leaves no report, as a query with `?failure` does.

**Targets and exceptions.** An expression for `sh:targetNode` runs once, with the shape as its focus node. One for `sh:deactivated` runs for the
focus nodes of a layer that meet `sh:condition`, before anything is calculated or checked for them. A shape or constraint is then ignored
for the nodes that give `true`, as if they met it. A result that is not one boolean is a failure, as the draft allows nothing else, and a
guess could hide violations. The draft reads a blank node without statements as an expression without results. For targets that is
accepted with a note. Elsewhere it is refused, as it is more likely that a part of the shapes is missing.

**`sh:expression`** runs once for all pairs of a focus node and a value node, as an `ASK` of a component does. Only a list with one
`true` will do, so the number of nodes matters, while the patterns of a rule only say which nodes there are. The expression is therefore
read in parts that each have a node only once, such as the members of `shnex:concat`. A node counts once for each part, and as often as it
is found for `sh:select`.

**`sh:nodeByExpression`** can ask for any shape with a name, and which one is only known once the expression has run. So the shapes have no
order in which each comes after those that ask for it. A pass of its own decides about the values, as for `sh:condition`. All
these constraints of a pass share the next one, and it only looks at what no other pass has decided, as the number of ways to a node can
double with each step. Such passes can be 64 deep, and a deeper one is a failure, as SHACL does not define shapes that refer to
themselves.

**`sh:select` and `sh:sparqlExpr`** run as they are written, with the evaluator of queries. Rules and the shapes that have rules
refuse them, and expressions for targets and `sh:deactivated`, since a rule becomes part of the rule program. The shapes of
`sh:condition` are checked as all others are, and can have them.

## Repeated results

The number of times that SHACL counts a result doubles with each level at which two shapes lead to the same nested one. After 40 levels it
is more than 10^12, which no disk has room for. So the report stops at 1,000, and a note with the focus node, path, value, shape and component
of the result says how often SHACL counts it. The report has a name for each repetition and writes one after the other, so memory does not
grow with their number.

A finding of the library is there once, and so is a line on stderr. `ShapeDetails::times` always has the number. It stops at the
largest one that 64 bits have, and the note then says "at least".

## The source of a result

`sh:sourceConstraint` is the query of a SPARQL constraint, or the value of `sh:expression`. For `sh:nodeByExpression` it is the shape
that the expression gives and the value does not conform to. The graph is in `dcterms:source`, as for other findings.

## How a note looks

```turtle
<report> a sh:ValidationReport ; sh:conforms true ;
  ekg-data-quality:note <note> .
<note> a ekg-data-quality:Note ;
  sh:sourceConstraintComponent ekg-data-quality:StatementWithoutEffect ;
  sh:focusNode ex:Parent ; sh:value owl:hasSelf ;
  sh:resultMessage "2 statements with owl:hasSelf are not used by the selected rules." .
```

These are notes: statements that no rule uses, links that are not followed, constraint components and terms of SHACL without an effect,
variables of a rule that have no value, results that are there more than 1,000 times, and personal data in the metadata of the run
([ADR 0013](../adr/0013-run-metadata.md)). The last one also has a line on stderr, even with `--quiet`. In the library a note is a finding of the
kind `WithoutEffect`.

[Rules that may not end](shacl-rules.md#rules-that-may-not-end) are a note too. Its `sh:sourceConstraintComponent` is
`ekg-data-quality:RulesMayNotEnd`, its focus node is the first of these rules, and its message names them all. In the library its kind is
`EndlessRules`. [Command line](../cli.md#notes-in-the-report) has a query that lists all notes.

## Terms that are not used

What happens with a term of the SHACL namespace depends on the term and on where it is:

| A term of the SHACL namespace | On a shape | On another node |
| --- | --- | --- |
| No version of SHACL has it | Refused | A note, if the node is read with the shapes |
| It says something about a shape, and the engine does not have it, such as `sh:js` | Refused if the shape takes part, otherwise a note | Makes the node a shape |
| It belongs to something else, such as `sh:returnType` | A note | Nothing |
| It says nothing that changes a result, such as `sh:name` | Nothing | Nothing |

- **A shape takes part** if it has a target, or if one that takes part refers to it. The data can ask for a shape too, with
  `sh:shape`, and so can an expression, with `sh:nodeByExpression`: it then takes part as well. This is known only during the run, which then
  ends as with other shapes that cannot be used.
- An unknown term is refused on any shape. If `sh:targetClass` is misspelled, the shape has no target, and would look like one that nothing
  uses.
- Of an input or a file with shapes, only what belongs to shapes, rules and components is read as such, so that a large file of data costs
  nothing. If all terms of a node are misspelled, it is data like any other, and nobody hears of it.
- `sh:resultAnnotation` on a query that is used has a note: the results are right, and lack what the annotation would add.
- The parameters of a function or of a type of targets are no shapes, also if they look like one.

## Shapes that nobody describes

A shape can refer to an IRI about which the shapes graph has no statement at all. The name is misspelled, or it is from a vocabulary that is
not there. DASH does so: `dash:IncludedScript` has a property shape of the vocabulary TOSH.

| Reference to such an IRI | What SHACL says | What happens |
| --- | --- | --- |
| `sh:property` | A value must be a property shape, which has a `sh:path` | A note. If a node has to be checked with the shape, the run ends with an error |
| `sh:node`, `sh:and`, `sh:or`, `sh:xone`, `sh:not`, `sh:qualifiedValueShape`, `sh:reifierShape`, `sh:someValue`, `sh:memberShape`, `sh:targetWhere`, `sh:condition` | It is a shape without constraints, to which every node conforms. With `sh:targetWhere` the shape is then for all nodes of the data, and `sh:condition` leaves out none | A note that says so, and that result |
| `sh:condition` of a rule | The same | The rules are refused, as the rule would infer facts about all its nodes |

- The note and the error name the shape and the missing IRI, and the error also a node that needed it. Nodes are checked side by side, so
  it is not always the first one. If the graph imports an ontology of which nothing was loaded, and the IRI begins with its name, they
  name it as the likely reason.
- If anything is stated about the IRI, or if it is a blank node, a value of `sh:property` without `sh:path` is an error at once. Nobody else
  can describe a blank node.
- It is also an error at once if a shape has `sh:closed sh:ByTypes`. What that allows depends on the property shapes of all classes,
  so a result could be wrong for a node that never gets to the shape.
- If an expression switches the statement with `sh:property` off for some nodes, the error comes for the others and also for these. With plain
  `sh:deactivated true` there is neither an error nor a note.
- With `sh:qualifiedValueShapesDisjoint`, a missing property shape next to it is needed as well.
- The library without the engine has no notes, so there it is always an error.
- All statements of the input are read once more to see whether one is about the IRI, and only if there is such a reference.

## How it is verified

- The W3C suites for SHACL 1.0 and 1.2 run unmodified, from the crate `shacl-conformance`. Every case passes, or the test names
  its other result: for functions that the engine does not have, and for cases for 1.0 that SHACL 1.2 decides in another way. Any other
  result fails, also an unexpected pass. [Conformance and testing](../conformance.md) has the numbers and explains each case.
- Random graphs and shapes are compared with a plain evaluation that follows the text of the standard node by node, and random queries over
  random graphs with another SPARQL engine, which runs once for each node.
- pyshacl-turbo is a reference outside of the tests here: the shapes of its benchmarks, DCAT-AP included, have to give the same
  results, apart from the wording of messages and known differences.
- Results are the same with 1 worker and many, with 1 MiB of memory and much, and with `check` and a normal run.
- The building that is entered as an owner is a result with `stated`, and none with `inferred`.
- Every refused construct ends with status 2: with `--shapes` before anything is written. In a normal run over inputs that have it, the facts
  are complete and the warning is there.
- The same shapes as an input, in a named graph and with `--shapes` have the same results for the same data. With `--shapes`, none of
  their statements is in the output, and a shape in the data that deactivates another has no effect.
- Each of the five severities and one of the user's own run with several sets, in the command and in the library, also for a nested shape and a
  condition of a rule.
- A great many equal results, and many levels with two shapes each, give 1,000 results and one note, in little memory.
- A reference to a shape that nobody describes is tested for each property of the table, with and without a node that needs it.
- Data without a mistake conforms, whatever the metadata of the run holds.
- Functions, types of targets and unused shapes with `sh:js` stand next to shapes that work, and each way to use such a shape is tested.
