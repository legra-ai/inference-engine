---
title: SHACL Inference Rules
permalink: /architecture/shacl-inference-rules/
nav_order: 40
grapharch:
  subject: urn:inference-engine:docs:shacl-inference-rules-design
---
# ADR 0026: SHACL Inference Rules

Status: Accepted. [Slices 1 to 4](#slices), and the paths and queries of slice 5, are implemented.

## Context

SHACL 1.2 has rules that infer facts, in a document of its own:
[SHACL 1.2 Inference Rules, draft of 18 December 2026](https://www.w3.org/TR/shacl12-inference-rules/).
A rule belongs to a shape, and then runs for each of the shape's target nodes, or stands alone. It is
a SPARQL `CONSTRUCT` query, or three expressions that give the subject, predicate and object of new
facts.

The engine already runs rules in [SPARQL 1.2 RL](0023-running-sparql-rl-rules.md) and
[checks shapes](0025-shacl-validation.md). The draft describes, in its appendix, how to translate
SHACL rules to SPARQL RL. So most of this is a translation in front of what exists, and not a new
evaluator.

There is one real difference. SPARQL RL puts rules in an order in which a `NOT` reads only complete
facts, and has no result if there is no such order. SHACL has no such demand. It runs the
rules again and again, in the order that their author gives, and keeps what a rule once inferred,
even if its `NOT` is false in the end. Two rules can each infer something because the other has not
done so yet, and SHACL then has both facts. The W3C tests require this.

## Decision

### On the command line

```sh
inference-engine data.ttl rules.ttl
```

**SHACL rules among the inputs are used**, as shapes are. The summary says how many. `--shapes FILE`
reads rules too, for data that is not trusted, and rules among the inputs are then only data. In the
library, `Engine::shapes` does the same.

| Command | Which rules run | What is validated |
| --- | --- | --- |
| A normal run | All that are not deactivated. If `sh:entailment` names rule sets, only those. | As in ADR 0025: what is stated |
| `check` | Those that `sh:entailment` asks for, by `sh:RulesEntailment` or a rule set. Without it none. | With `sh:entailment`, the facts of the rules too, as the standard requires |

`check` follows the standard: a validator runs rules only if the shapes graph says so. A normal run is
there to infer, so it needs no such statement.

### Together with named rules

`--rules rdfs` or the default run in each layer together with the rules of that layer, as they do
with a SPARQL RL file. A conclusion of either is a premise of the other. For SHACL rules alone,
`--rules none` is new. SHACL rules and a SPARQL RL file in one run are refused, as nothing defines which
layers come first.

### Two ways to run a layer

The draft says that all rules of a layer run again until nothing is new, group by group in the order of
`sh:order`. Doing that literally reads every fact in every round.

1. **If the order cannot matter, the engine takes its fast path.** That holds for a layer whose
   rules have no aggregate, no condition, no `sh:runOnce` and no [query for the store](#queries-that-become-no-rules),
   and have a `NOT` only about the stated facts. A term that a rule calculates, as with `BIND`, is always the same one, and so is a
   [new blank node](#new-blank-nodes). Any order then has the same result, and the layer is one fixpoint that reads only what is
   new in each round.
2. **Otherwise it does what the draft says**, step by step: the rules that run once, then groups by
   `sh:order`. All rules of a group read the same facts, and what they infer is there for the next
   group. The named rules that run beside them, such as `rdfs`, are at their fixpoint before each step.
   Rules without the parts above still read only what is new.

The second way has a result where SPARQL RL has none. A conclusion stays if its `NOT` becomes false
later, also if a named rule made it false. A rule that counts its own results never ends, and the
limits of the run end it.

### New blank nodes

A rule makes a new blank node once for each target node and each solution of its query, however often it
runs. In the draft, each execution makes another one, so a rule with a blank node in its template runs
forever unless it has `sh:runOnce`. Where the draft has an end, the result is the same, but for one case:
a solution that is found in two rounds and is ruled out after that has two nodes in the draft, and one
here. The rule belongs to the identity of the node, and the way to the target does not: two shapes
that lead to the same target node give one new node.

Every variable of the `WHERE` part counts, also one that the template does not use, and equal solutions get a number each. So if an
`OPTIONAL` has no value in one round and has one in a later round, that is another solution, and there is a second node.
The first one stays, as every conclusion does. The draft has the same two nodes, and more of them.

A rule set with `sh:ruleProcessor "SRL"` asks for the order of SPARQL RL. It runs as such a file does,
with the same checks and errors.

### Targets, conditions and expressions

- **Targets** become patterns in front of the rule, so they are joined and not looped over. They are
  read again for new facts, as the draft requires: a node that a rule makes an instance of a class
  is then a target. Instances of subclasses count, also of subclasses that a rule infers. A rule that
  makes blank nodes makes them once for each target, however many ways lead to it.
- **Conditions** (`sh:condition`) use the passes of the validation. Before each step they check the
  targets of its rules against the shapes. A row for each value says which node it came from, and with
  these rows a failure goes from a nested shape back to the target. The nodes that conform are the rows of a
  relation, which the rule joins with. New facts can take nodes out of it as well, so it is made again each
  time, and a layer with a condition always runs in steps. Results of the same
  severities count as [in a report](0028-shacl-reports.md). A rule set with `sh:ruleProcessor` cannot have conditions: the order that it finds is about the
  patterns of the queries only.
- **Triple rules** become patterns, one rule for each way in which their expressions give a triple. An
  expression gives a list, and what counts here is which nodes are in it. `shnex:count` counts the list,
  so it is only for expressions that give each node once. A path that starts from the nodes of another path
  is refused. An expression that always fails is refused before the run.
- **Functions of SPARQL** in expressions are those of the rules, so nothing is calculated in a second way. An
  argument with several nodes and a function without a result are failures in the draft, and the data
  decides whether that happens. So such an expression brings a check with it: a rule that concludes
  something only if the expression fails for a focus node. The run then ends with an error that names the
  function and the node. In a layer that runs in steps, the check is made with the step of its rule.
- **Paths with `*`, `+` and `?`** become [relations with recursive rules](#repeated-paths).
- **A `BIND` that can fail** splits a query. In SPARQL the solution goes on without the value, and a triple of the template that
  needs it is left out. A rule drops such a solution. So the query becomes one rule for the solutions with a value, and one
  for those without it, which tests that the expression fails and has only the triples that do not need the value. In the second one, whatever reads
  the variable is settled in advance: `BOUND` is false, `COALESCE` goes on to its next argument, an expression has an error, and a pattern
  can give the variable a value. Each solution belongs to one of the rules, and both make the same new nodes for it as one rule
  would. Nothing is split if every triple needs the value, if a `FILTER` drops the solution, or if the expression always has a value. Each further variable
  can double the rules. A query for more than 16 is one for [the store](#queries-that-become-no-rules).
- **Rule templates** are filled in before anything else and are then SPARQL rules.
- **`GRAPH <urn:graph:base>`** around the whole pattern is `GROUND` of SPARQL RL. The targets are still those of the whole
  graph. Around another part, the query is one for [the store](#queries-that-become-no-rules), which evaluates that part over
  the facts that `GROUND` reads.
- **Temporary triples and expected derived triples** take part in the run, and are left out of what
  it writes. [The next section](#facts-that-are-no-result) says how.

### Repeated paths

A path with `*`, `+` or `?` becomes a relation with pairs of nodes: where it starts, and where it leads. Recursive rules
fill it in the same fixpoint as all others, so they read only what is new, and named rules such as `rdfs` feed them. The
relation is a set, so a cycle ends, and each pair counts once, as SPARQL says. Its rows are beside the facts, in the
same sorted storage, and nothing else reads them.

- **The start.** A path starts at the end that has a value: a constant, then a variable that the patterns beside it give a
  value. These patterns are the first premises of the rules, so a path from one node does not cause the closure of the graph.
  A `NOT EXISTS` and a `SELECT` take the values from outside. If neither end has a value, the path starts at every node.
- **No steps.** `*` and `?` lead from a value to itself. SPARQL makes a difference here (18.5): a term that the query names
  leads to itself even if no statement has it, and between two variables "t in nodes(G)", so only the subjects and objects of the graph do.
  A variable that has a value already is still a variable:
    - `$this` and the parameters of a template. "Values Insertion" of SHACL 1.2 SPARQL Extensions replaces "each occurrence Y of a Basic
      Graph Pattern, Property Path Expression, Graph(Var, pattern) in X with join(Y, Table(μ))", so the path itself does not have the value.
      Constraints in SPARQL do the same.
    - Those that `NOT EXISTS` takes from outside. SPARQL 1.2 starts each group in it with the solution outside: "Let G := ContextSolution",
      and "eval( D(G), ContextSolution, μctx ) = multiset that contains only μctx". The path is joined with that one, too.

  The value can become a node in a later round, and the path leads to it from then on. So a `NOT` with such a path
  reads all facts, unless its rule shows that the value is a node, as with `$this a :C` or `sh:targetClass`, or that the path has a step, as it
  leads to another IRI. A rule that reads all facts there has to wait for itself in a rule set for the order of SPARQL RL, and is refused.
  A node expression has the values themselves as its start.
- **No steps in a sequence.** SPARQL 1.2 (18.5) defines a sequence with a variable in the middle: "Let V be a fresh variable. ppeval(X, Seq(ppe1,
  ppe2), Y) = ToMultiSet( Project(ToList(A), PV) ) where A = Join( ppeval(X, ppe1, V), ppeval(V, ppe2, Y) )". So `:alone (:p?/:q?)+ ?y` gives
  nothing if no statement has `:alone`: `ppeval(:alone, :p?, V)` has `:alone` as V, as the query names it, but `ppeval(V, :q?, ?y)` is between two
  variables and only has nodes of the graph. `:alone (:p?)+ ?y` has no sequence and gives `:alone`.
- **Inside a repeated path** the number of ways does not matter. So `|` becomes one rule for each side, and `!` a filter.
  A path that stands for more than 1,000 sequences of properties is refused.
- **Outside of one**, each way counts. A choice of different properties in one direction, and a negated set in one
  direction, are one pattern with a filter for the predicate. All others need a union:
  [the store](#queries-that-become-no-rules) evaluates such a query, and a triple rule is refused.
- **`!` is a set.** Two nodes are one solution of `!:p`, however many other properties lead from one to the other, while
  `:q|:r` has a solution for each of its two. The pattern finds both of them once for each property. So where the number of
  solutions matters, a step with `!` becomes a relation of pairs like a repeated path: in a `SELECT` with a `COUNT` or `SUM`,
  and in a query that makes a new term for each solution, with a blank node in its template, `UUID()` or `STRUUID()`.
  Everywhere else the pattern stays, as the facts are the same and there is nothing to store.
- **`COUNT(DISTINCT *)`** does not compare the predicate that the pattern has for such a step, as SPARQL does not know it.
  It compares the blank nodes of a pattern and the nodes between the steps of a sequence, which are variables in SPARQL
  (SPARQL 1.2, 18.3.2.2 and 18.3.2.5). It does not if the sequence is inside of `^`, `|`, `*`, `+` or `?`: then the path has
  only its two ends (18.5).
- **`NOT EXISTS`.** If a path in it starts at a value from outside, the layer runs in steps.

The relation grows one step of the path per round. Doubling the length in each round would need fewer rounds, but it
joins pairs of nodes with each other, and would find the pairs between all nodes on the way and not only those from the start.

A release build of the command, reading the file and writing the facts, with `--rules none`:

| Data | Query | Facts | Processor time |
| --- | --- | ---: | ---: |
| A tree of 1 million nodes, 10 children each | `:root :p+ ?y` | 999,999 | 1.3 s |
| The same tree | `?y :p* :leaf` | 7 | 1.0 s, most of it to read the file |
| The same tree | `?x :p+ ?y` | 5,876,544 | 3.0 s; 3.0 s with `--max-memory 64`, which used 108 MiB |
| A chain of 10,000 nodes | `:first :p+ ?y` | 10,000 | 2.5 s |
| A chain of 4,000 nodes | `?x :p+ ?y` | 8,002,000 | 30 s |
| A chain of 100,000 nodes | `:first :p+ ?y` | 100,000 | 21 s |

Two rules that say the same with a property of their own need 2.7 s, 1.7 s, 17 s and 12 s for the last four. So a tree costs little, and
a long chain costs its many rounds, in either way.

### Queries that become no rules

Rules cannot say `OPTIONAL`, `UNION`, `ORDER BY` and some other parts of SPARQL. The evaluator of [ADR 0025](0025-shacl-validation.md),
slice 4, evaluates a query with such a part. The rest of the program does not know the difference:

1. The query is translated first. Only if no rules say the same, it is one for the evaluator. If that cannot run it
   either, the rules are refused with the reason and the place.
2. Each triple of its template becomes a rule with one premise: a relation with the terms that differ between the
   solutions. What the template names itself stays in the conclusion of the rule. So the rest of the program sees what the rule can conclude,
   and `sh:tempTriple` works as before.
3. Before each step, the store evaluates the queries of that step over the facts of now, and makes their relations anew, as it
   does for conditions. The target nodes come from the pass for conditions, once each, and a rule without a shape runs once.
   All target nodes are evaluated together.
4. The layer runs in steps, as nothing is known about how such a query changes with new facts.

Both ways are kept. A translated rule reads only what is new, and most rules can be translated. The evaluator reads
all facts of its patterns in each round.

A query for the evaluator can make any term, so the literals of the run are compared by their values, as for a rule with `BIND`.
A rule set with `sh:ruleProcessor "SRL"` cannot have such queries: its language does not have these parts, and must refuse them.

Both ways are tested against each other: a switch that only tests have sends queries that become rules to the evaluator
too, and random rules must infer the same facts either way.

What it costs, in a release build on a shared arm64 server, with the default memory and with `--max-memory 64`. The first
three rows are one rule that goes along a chain, one node in each round:

| Rules | Default | 64 MiB |
| --- | --- | --- |
| Chain of 1,000 nodes, a rule that reads only new facts | 0.35 s | 0.23 s |
| Chain of 1,000 nodes, the same rule with an `OPTIONAL` | 1.5 s | 0.8 s |
| Chain of 10,000 nodes, a rule that reads only new facts | 3.3 s | |
| Chain of 10,000 nodes, the same rule with an `OPTIONAL` | 113 s | |
| 20 rules that make 2 million facts, and one more ordinary rule | 1.2 s | 2.1 s |
| The same 20 rules, and one with an `OPTIONAL` | 7.2 s | 8.7 s |
| The same, with a higher `sh:order` for the `OPTIONAL` | 6.6 s | |
| The same, with the `OPTIONAL` in a layer of its own | 1.7 s | 2.8 s |

So the number of rounds decides. A layer of its own avoids most of the cost, if the rule feeds no other. The guide
says so, and names the parts of SPARQL that do this.

### Facts that are no result

Values of properties with `sh:expectedPredicate` are gone after their layer, and triples with a reifier that has
`sh:tempTriple true` are gone after the last one. The engine never takes a row out of a graph, as every
index and every count relies on that. A program with such facts runs on **drafts** instead:

1. A draft is a copy of the graph. It shares the rows of the input, and nothing in it is written or counted.
   The rules run there with the named rules, and the draft keeps the conclusions of the SHACL rules apart.
2. A layer with expected facts ends its draft. The next draft starts with the input and with what
   the SHACL rules concluded until then, so no trace of the expected facts is left.
3. After the last draft, the temporary triples are removed from these conclusions. The graph itself then starts with
   the rest, and only the named rules still run on it.

All of this is done by sorting rows and reading them side by side, in scratch storage. A program without
such facts has no draft and runs as before.

The draft says nothing about named rules, so these are decisions of this engine:

- **A conclusion of a named rule stays only if it follows from facts that stay.** If a temporary fact has a
  property with an `rdfs:range`, the type that follows from it is there for the SHACL rules, and is gone at the end.
- **A conclusion of a SHACL rule stays**, whatever it was concluded from, as the standard says.
- **A finding about a temporary or expected fact is no finding.** The named rules find contradictions in the graph
  as it is at the end. A conclusion that no graph can have, such as a wrong datatype, is reported if it is not
  temporary.
- **Equal terms need a reason that stays.** If two terms are equal only because of a fact that is taken back, the
  conclusions under their common name cannot be told apart again. The run ends with an error that says so.
- **Only a SHACL rule makes a triple temporary**, and only a triple that a SHACL rule concluded. A mark in the input
  changes nothing, and a statement of the input always stays.
- **With a temporary triple goes all that rules concluded about its reifier**, also if this
  reifies another triple as well. That is what the draft says when it removes the annotations.

A rule can also have a variable as predicate, and `sh:tempTriple` can be its value. Such a program uses drafts if
the input has the term `sh:tempTriple`, or if a rule can make new IRIs or take terms out of a triple term.
A rule set with `sh:ruleProcessor "SRL"` can have neither kind of fact: the appendix of the draft leaves both
out of that language.

The focus nodes for expected facts are the targets of a shape, and what its `sh:property`, `sh:node`, `sh:not`,
`sh:and`, `sh:or`, `sh:xone` and `sh:qualifiedValueShape` pass on. Other ways to a shape are refused. So are
values that need the values of another such property, as the draft gives no order for them.

### All of the rules or none

Rules are read, translated and checked as a whole, before an output is opened. A part that the engine
does not support, or an unknown `sh:ruleProcessor` or rule type, is a refusal that names the rule and
the part.

| Rules from | `check` | A normal run |
| --- | --- | --- |
| `--shapes` | Status 2 | Status 2 |
| The inputs | Status 2 if `sh:entailment` asks for them | Goes on without the SHACL rules, with a warning in the report |

This is what ADR 0025 has for shapes.

### Slices

The W3C has 49 tests for this, and all of them pass.

| Slice | What it adds |
| --- | --- |
| 1 | SPARQL rules that can be translated, alone or with targets; prefixes, templates, layers, deactivated rules and shapes, rule sets, `sh:entailment`, `sh:ruleProcessor "SRL"` |
| 2 | The second way to run a layer: `sh:order`, `sh:runOnce`, `NOT`, aggregates and new terms |
| 3 | Triple rules, and `sh:condition` with the constraints that the validation has |
| 4 | Expected derived triples and temporary triples |
| 5 | The other node expressions, and the rest of SPARQL, such as `OPTIONAL`, `UNION` and `ORDER BY`, with the evaluator of ADR 0025, slice 4. The queries are done. |

After slices 1 and 2 most published rules run. The documentation does not claim conformance before
slice 5 is done, and says which parts are missing until then.

### The scheduler that the library has

`shacl12::Controller` runs the steps of the draft over a store that a program brings. The engine does
not use it: its store and joins need the two ways above in one place. It stays until slice 2 is
released, and is then removed.

## Alternatives

- **Require `--shacl-rules` or `sh:entailment` in a normal run too.** It is safer for data from
  strangers, but a file with rules that silently do nothing is a surprise, and `--shapes` already
  exists for data that is not trusted.
- **Refuse what SPARQL RL refuses.** This is simple and each result would have one clear meaning. It
  would not be SHACL, and would fail approved W3C tests.
- **Always run literally, as the draft says.** One way instead of two. A transitive rule over a
  million facts would read all of them in each round.
- **A SPARQL query engine for the rules.** It would run all of SPARQL at once, but beside the
  engine: with no spilling to disk, equality or proofs, and with joins of its own.
