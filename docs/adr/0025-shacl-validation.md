---
title: SHACL validation
permalink: /architecture/shacl-validation/
nav_order: 39
grapharch:
  subject: urn:inference-engine:docs:shacl-validation-design
---
# ADR 0025: SHACL validation

Status: Accepted. Slices 1 to 3 are implemented.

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
inference-engine check data.ttl shapes.ttl
```

**Shapes among the inputs are used**, whichever file or named graph has them. Those of all graphs
together are the shapes graph, and it applies to the data of every graph. This works with `check`
and with a normal run, which then writes its facts as before. Results go into the one validation
report that a run already has, after the findings of the rules. The summary says how many shapes
were used, so that a file without any is noticed. A run whose inputs have no shapes does no work
for this.

An input is also data: its statements are reasoned over, checked and written. `--shapes FILE`,
which can be repeated, reads shapes that are not. If it is given, the shapes graph comes from these
files alone, and shapes among the inputs are data. That is for

- output without the shapes;
- data that is not trusted, which could bring shapes of its own or switch others off with
  `sh:deactivated`;
- shapes that are themselves the data to check.

Shapes are a reason to check: `check` accepts `--rules rdfs-core` if `--shapes` is given or the
inputs have shapes. If they turn out to have none, it ends with status 2, as nothing was checked.

`sh:shapesGraph` in the data and `owl:imports` in the shapes are not followed, as the engine loads
nothing that it was not given. The report says so in a note ([ADR 0028](0028-shacl-reports.md)).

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
one that requires a grandparent which only a rule derives. Equal terms are then one node, their
representative. The axioms that hold in every graph are left out, unless the output has them: a
shape for all properties is not about `rdf:type`.

`stated` is also what SHACL says: it uses no inference, except that an instance of a subclass
is an instance of the class. That applies with both values.

If the shapes graph has `sh:entailment` for RDFS or OWL 2 RL, SHACL requires that inference. The
run then uses `inferred` and says so. It is refused if the selected rules do not include that
regime, or if `--shapes-on stated` was given. Any other regime is refused.

### Each graph by itself

The data of the default graph and of each named graph is validated separately, like everything else
in the engine. A class hierarchy in another graph of the data is not seen, but one in the shapes graph
is, as SHACL allows. Turtle files all go to the default graph.

### All of the shapes graph or nothing

The shapes are read, checked and compiled as a whole. Problems are

- a shapes graph that is not well-formed;
- a construct that the engine does not have yet, on a shape that takes part ([ADR 0028](0028-shacl-reports.md));
- a shape that refers to itself, directly or through others, for which SHACL defines no result;
- a `sh:pattern` that needs a back-reference, which has no bounded running time.

| Shapes from | `check` | A normal run |
| --- | --- | --- |
| `--shapes` | Status 2, before an output is opened | The same |
| The inputs | Status 2 | Goes on without validation, with one `sh:Warning` that names the shape and the part |

A normal run over data that happens to have such a shape worked before, so it still does. It does not
validate with the other shapes, as a report from half of them could be taken for all. Nothing is
skipped in silence. Deactivated shapes are left out, as SHACL says.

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

**Conditions come first.** `sh:condition` and `sh:targetWhere` name shapes that decide which nodes another
shape is for. They have to be known before that shape gets its focus nodes, so they are a pass of their
own, for all nodes together. A condition can have conditions, and each level is one more pass within the one
before; more than 64 levels are refused. `sh:targetWhere` is about every node of the graph. If its shape needs
a class or a value for a property, only the nodes with one are looked at.

**Nodes are compared by a hash of their values.** For `sh:uniqueValuesFor` all values of a node are sorted and
hashed, and nodes with the same hash are found by one more sort. So a node can have any number of values.

**A query runs once for all nodes that it is asked about.** The nodes, or the pairs of a node and a value, are the
rows that the query starts with, and each solution has the place of its row. So a million nodes are one join, and
not a million queries. An `ASK` query gives the rows that are good, and the others are results. Results with the same
node, path, value and message are one row, with the number of times.

**A query can fail.** SHACL lets a solution say so with `?failure`. The run then has no validation report, as with
shapes that cannot be used. In a condition of a rule it ends the run, since facts depend on the answer.

**A constraint component without an effect is reported.** SHACL wants a component to be ignored if the shape has no
value for a parameter that is required, or if the component has no query for that kind of shape. That is easily a
spelling mistake, so the report has a note about it.

Runs, workers, memory and spilling are those of
[ADR 0015](0015-sorted-column-runs.md). No result, target set or shape answer is held in memory
as a whole. The number of pairs of a `*` path can grow with the square of the graph; the limits of
a run apply to it.

`sh:pattern` uses an engine whose time grows linearly with the text.

**Patterns follow XPath 3.1, to which SPARQL 1.2 refers.** The module `xpath_pattern` reads the syntax and
refuses everything else, such as `a++`, since a pattern of another language can silently mean something else.
What XPath does not have, but what can mean nothing else, is accepted: a backslash before punctuation that
needs none, such as `\/`, and a `]` or `}` that closes nothing. By itself the module refuses these too; the
engine turns them on with an option. The module is usable by itself. For others it can also do back-references, with the feature
`xpath-back-references` and a limit on the steps; the engine still refuses them.

### Queries run once for all focus nodes

A SPARQL constraint has one query, and SHACL defines its results by one evaluation for each focus node. The
engine evaluates it once, for all focus nodes together. Each solution has the number of its focus node beside
the values of its variables, and `OPTIONAL`, `UNION`, `EXISTS`, `MINUS` and paths are joins of sorted runs, as
in the rest of the engine. So solutions go to disk like facts do.

- **Values from outside go into every part.** `$this` and the other pre-bound variables have their value in each
  pattern, path, expression and template, also inside `EXISTS` and in a `SELECT` that does not project them.
  This is not the same as one `VALUES` at the start of the query. It is more than the draft of SHACL 1.2 SPARQL Extensions
  says, which joins the values with each basic graph pattern and each path. SPARQL has no such pattern in a group that
  starts with `VALUES` or a `SELECT` (SPARQL 1.2, 18.3.2.9). So a `FILTER` there would have no value for a parameter,
  its error would drop the solution, and a shape would pass data that it was written to find. Here a
  parameter gives the same solutions as the same constant in its place. That also decides about `HAVING`: without
  `GROUP BY` there is one group, also for a node without matches. Values are not joined anywhere, so there are as many solutions as without them.
- **`DISTINCT`, `LIMIT`, `OFFSET`, `ORDER BY` and aggregates count for each focus node**, also in a `SELECT`
  inside of the query. An aggregate without `GROUP BY` has a solution for a focus node without matches too:
  `COUNT` is 0 there.
- **All terms have one order.** SPARQL leaves open how some terms are ordered. The engine always takes no value,
  blank nodes, IRIs, numbers, strings, booleans, dates and times, durations, other literals, and then triple
  terms. Equal values such as `1` and `1.0` go by their text.
- **`LIMIT` leaves the same solutions each time.** Where `ORDER BY` does not decide, or is missing, the terms of
  the solutions decide, in that order. The same goes for `SAMPLE`, which takes the first value, and for
  `GROUP_CONCAT`. SPARQL allows any choice here, so other engines can give other solutions. One case stays open:
  a blank node that a rule made can have another label in the next run, and with it another place.
- **Terms that a query makes** get an identifier, so that a report can show them. They are in no statement, and
  no count and no output of facts has them.
- **What the engine cannot evaluate yet is refused before the run**, with the construct and its line and column.
  A query can use about 30 variables together.

The tests compare random queries over random graphs with another SPARQL engine, which runs once for each node.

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
| `sh:Info` | `false` | 0 |
| All others | not changed | 0 |

This is the default. [ADR 0028](0028-shacl-reports.md) has the setting for other severities, and what else a report
says. As SHACL 1.2 requires, the same set decides whether a nested shape conforms.

Results are sorted, and do not depend on workers or memory. The first problems on stderr include
them, and personal data is withheld there as before. `--strict` is about contradictions and does
not change: it ends on none of these results.

### Calculated values

`sh:values` and `sh:defaultValue` add to the values of a property shape. Their expressions have the
translation that rules use ([ADR 0026](0026-shacl-inference-rules.md)), so both know the
same ones. Only the limits on size differ: a query has at most 30 variables, and a rule can have more.
For a check, each expression becomes queries that run once for all focus nodes of the
shape, before the shape is checked. A default runs only for the nodes without a value. What an
expression gives is no fact, and an expression that fails for a node leaves no report, as a query with
`?failure` does.

An expression for `sh:targetNode` runs once, with the shape as its focus node. One for `sh:deactivated`
runs for the focus nodes of a layer that meet `sh:condition`, before anything is calculated or checked for
them. A shape or constraint is then ignored for the nodes that give `true`, as if they met it. A result that
is not one boolean is a failure, as the draft allows nothing else, and a guess could hide violations.
The draft reads a blank node without statements as an expression without results. For targets that
is accepted with a note. Elsewhere it is refused, as it is more likely that a part of the shapes is missing.

`sh:expression` runs once for all pairs of a focus node and a value node, as an `ASK` of a component does. Only a
list with one `true` will do, so the number of nodes matters, while the patterns of a rule only say which
nodes there are. The expression is therefore read in parts that each have a node only once, such as the members of
`shnex:concat`. A node counts once for each part, and as often as it is found for `sh:select`.

`sh:nodeByExpression` can ask for any shape with a name, and which one is only known once the expression has run. So the
shapes have no order in which each comes after those that ask for it. A pass of its own decides about the
values, as for `sh:condition`. All these constraints of a pass share the next one,
and it only looks at what no other pass has decided, as the number of ways to a node can double with each step. Such passes can be 64 deep, and a deeper one is a failure, as SHACL does not define
shapes that refer to themselves.

`sh:select` and `sh:sparqlExpr` run as they are written, with the evaluator of slice 4. Rules and the
shapes that have rules refuse them, and expressions for targets and `sh:deactivated`, since a rule becomes part of the
rule program. The shapes of `sh:condition` are checked as all others are, and can have them.

### Slices

| Slice | What it adds |
| --- | --- |
| 1 | Shapes among the inputs, `--shapes`, reading and checking shapes, targets by node, class and property, one property as path; class, datatype, node kind, counts, ranges, lengths, pattern, `sh:in`, `sh:hasValue` |
| 2 | The rest of SHACL 1.0 Core: all paths, languages, pairs of properties, `sh:closed`, logic, nested and qualified shapes, `--shapes-on inferred`, `sh:entailment` |
| 3 | What SHACL 1.2 Core adds: `sh:targetWhere`, `sh:condition`, lists, `sh:singleLine`, `sh:subsetOf`, `sh:someValue`, reifiers, `sh:rootClass`, `sh:uniqueValuesFor`, closing by types, and annotations of single constraints |
| 4 | SPARQL constraints and components, with an evaluator for `SELECT` and `ASK` on top of [ADR 0023](0023-running-sparql-rl-rules.md) |
| 5 | Node expressions: `sh:values` and `sh:defaultValue`, SPARQL as an expression, `sh:targetNode` and `sh:deactivated`, then `sh:expression`, `sh:nodeByExpression` and functions of your own. [ADR 0026](0026-shacl-inference-rules.md) has SHACL Inference Rules and their own slices |
| 6 | pyshacl-turbo uses the engine |

Each slice is released when it is ready.

### pyshacl-turbo

pySHACL differs from the standard in some places, and pyshacl-turbo reproduces these exactly. This
engine follows the standard. The differences become a profile, `pyshacl-0.40.2`, that pyshacl-turbo selects and that
others can use as well ([ADR 0029](0029-one-profile-switch.md)). `python-owlrl7-compatible` is planned for owlrl-turbo in the same way.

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
- Every refused construct ends with status 2: with `--shapes` before anything is written. In a normal
  run over inputs that have it, the facts are complete and the warning is there.
- The same shapes as an input, in a named graph and with `--shapes` have the same results for the same
  data. With `--shapes`, none of their statements is in the output, and a shape in the data that
  deactivates another has no effect.
- `check` and a normal run have the same results.

## Alternatives

- **Use the validator of pyshacl-turbo.** It needs unpublished, modified copies of Oxigraph crates, so
  a published crate cannot depend on it. It would also be a second engine, with a copy of the
  graph in memory.
- **Only use shapes from `--shapes`.** People would have to know the option, and a shapes file given as
  an input would be ignored without a sign.
- **Check inferred facts by default.** Mistakes would be hidden without a sign, as shown above.
- **Validate one node at a time.** Simple, and good for a few nodes. For millions it is a random
  read for each, which is what ADR 0015 did away with.

## Consequences

- One command finds missing data and contradictions, and writes one report.
- A run with shapes can have results in one part that the other part contradicts: a building that is
  an owner is wrong for the shape and a person for the rules. Both are true of what they look at.
- The store has to keep the statements of the input apart from inferred facts and from
  representatives of equal terms, up to the validation.
