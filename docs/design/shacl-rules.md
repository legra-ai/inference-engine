---
title: SHACL rules
description: How rules in SHACL become a rule program, when they run in steps, and how paths, queries and temporary facts work.
permalink: /design/shacl-rules/
parent: Design
nav_order: 20
grapharch:
  subject: urn:inference-engine:docs:shacl-rules-design
---
# How rules in SHACL run

[ADR 0026](../adr/0026-shacl-inference-rules.md) has the decisions, and [Command line](../cli.md#rules-in-shacl) shows how to
write and use such rules. This page explains how they become the rule program that all rules of the engine run in, and why
the result is that of the draft.

## Two ways to run a layer

The [draft](https://www.w3.org/TR/shacl12-inference-rules/) says that all rules of a layer run again until nothing is new, group by
group in the order of `sh:order`. Doing that literally reads every fact in every round.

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

## New blank nodes

A rule makes a new blank node once for each target node and each solution of its query, however often it
runs. In the draft, each execution makes another one, so a rule with a blank node in its template runs
forever unless it has `sh:runOnce`. Where the draft has an end, the result is the same, but for one case:
a solution that is found in two rounds and is ruled out after that has two nodes in the draft, and one
here. The rule belongs to the identity of the node, and the way to the target does not: two shapes
that lead to the same target node give one new node.

Every variable of the `WHERE` part counts, also one that the template does not use, and equal solutions get a number each. So if an
`OPTIONAL` has no value in one round and has one in a later round, that is another solution, and there is a second node.
The first one stays, as every conclusion does. The draft has the same two nodes, and more of them.

## Rules that may not end

A rule that counts its own results makes a new number in every round. The draft allows that, and without a limit nothing
shows why the run goes on. So the engine looks for such rules before the run and warns.

The test is that of weak acyclicity, which is known from the exchange of data between databases. Its graph has a node for
the subject, predicate and object of each triple in the heads of a layer. If a rule reads a term that can come from one of these
places and writes it to another, there is an edge between the two. If it makes a new term, there is a marked edge from every place
that the new term depends on:

- the variables of a calculation with `+`, `-`, `*`, `/`, `CONCAT`, `REPLACE`, `ENCODE_FOR_URI` or a hash. Other functions give a part or another
  form of their argument, and of their own results they make no new terms without end. They count as copies, and so do `MIN` and `MAX`.
- for `COUNT` and `SUM` all variables of the group but its keys, as each solution changes them
- for a new blank node all variables of the solution

A circle with a marked edge is a warning, one for each circle. Without one, the terms have an end, and so has the layer.

- Only places that can match count: a pattern reads a head if the two unify and no `FILTER` on a property or class rules it out. A
  variable that also has to match statements which no rule makes has only the terms of the input.
- Rules with `sh:runOnce` are left out, and each layer is looked at by itself.
- **A counter with a limit counts as a copy**, as it is the usual and right way to count: `?n + 1` with `FILTER (?n < 10)`. The step and the
  limit are integers that are written out, the limit is in the direction of the step, and the filter is for the whole rule. Each result
  is then no further from 0 than what was counted, or than one step after the limit. That also holds if other counters of the circle go
  the other way. Any other new term in the circle still gives the warning.
- **A circle is no proof.** `?n * 2` with `FILTER (?n < 10)` has an end, and so has a sum along a tree.
- **What cannot be looked into gives no warning**, as a wrong one costs more trust than a missing one: queries for the store, terms inside triple
  terms, the named rules, and values that shapes calculate. The [guide](../cli.md#the-order-of-rules-in-shacl) says so.
- **Many rules that read the same property** do not each get an edge from every head with it. The heads lead to one shared triple, and
  the patterns read that. So the work grows with the number of rules, also if all of them read any property.
- On stderr the warning is there before the run, unless the caller gave `--max-rounds` and so knows about it. The library gives the
  finding before the rules run.

## Rule sets with a processor

A rule set with `sh:ruleProcessor "SRL"` asks for the order of [SPARQL RL](../sparql-rl.md). It runs as such a file does,
with the same checks and errors.

## Targets, conditions and expressions

- **Targets** become patterns in front of the rule, so they are joined and not looped over. They are
  read again for new facts, as the draft requires: a node that a rule makes an instance of a class
  is then a target. Instances of subclasses count, also of subclasses that a rule infers. A rule that
  makes blank nodes makes them once for each target, however many ways lead to it.
- **Conditions** (`sh:condition`) use the passes of the validation. Before each step they check the
  targets of its rules against the shapes. A row for each value says which node it came from, and with
  these rows a failure goes from a nested shape back to the target. The nodes that conform are the rows of a
  relation, which the rule joins with. New facts can take nodes out of it as well, so it is made again each
  time, and a layer with a condition always runs in steps. Results of the same
  severities count as [in a report](../adr/0028-shacl-reports.md#severities-and-the-exit-status). A rule set with `sh:ruleProcessor` cannot have conditions: the order that it finds is about the
  patterns of the queries only.
- **Triple rules** become patterns, one rule for each way in which their expressions give a triple. An
  expression gives a list, and what counts here is which nodes are in it. `shnex:count` counts the list:
  its parts one by one, and then adds them. A path with several ways to a node is one relation there, so the node counts once. The group is for each start, which is
  evaluated outside. A path without a step has the start itself as a case of its own, if no statement has that node.
  A path that starts from the node of another expression brings a check for a second node with it. An expression that always fails is refused before the run.
- **A branch without a use** is not evaluated, as the draft wants, so it cannot fail. For a `shnex:if` whose condition
  no data can change, the other branch is not translated at all. If the data decides, an expression in a branch that always
  fails does not refuse the rule. It gives no node, and brings a check that matches where the condition holds. A `sh:defaultValue`
  is such a branch too: nodes with a value do not need it.
- **`shnex:sum`, `shnex:min` and `shnex:max`** are one value of the different nodes of several patterns. These nodes
  become one relation with a rule for each pattern, and all of these rules fill the same groups. A sum adds the parts of
  its list one by one, as a count does, because a node can be in several of them. The sum of an empty list is 0, and an
  empty list has no smallest or largest node. A node that is no number ends the run if a sum needs it, with an error that
  names the node it is calculated for. The smallest and the largest are those of the order of SPARQL, which this engine
  extends to all terms, so they never fail. The rules of one group run together, after all that they read is complete.
  If an expression has one node at most, that node is its smallest and largest one, so nothing is grouped. Whether there is
  a smallest node depends on the patterns of the nodes only. So `sh:defaultValue`, `sparql:coalesce` and conditions can ask for
  one that is missing. A new term, as of `sparql:bnode`, cannot be one of several nodes: each rule that has the value would
  make another term, so this is refused. A sum in an argument of `coalesce`, `if`, `&&` or `||` is refused if the data decides
  whether it fails, as for all other failures there.
- **Functions of SPARQL** in expressions are those of the rules, so nothing is calculated in a second way. An
  argument with several nodes and a function without a result are failures in the draft, and the data
  decides whether that happens. So such an expression brings a check with it: a rule that concludes
  something only if the expression fails for a focus node. The run then ends with an error that names the
  function and the node. In a layer that runs in steps, the check is made with the step of its rule.
- **`coalesce`, `if`, `&&` and `||`** can have a result although an argument is an error, has no node or has several.
  The draft calls all three the same for them. So their arguments bring no checks. Each becomes one calculation for each case that
  the data can be in, and the engine calculates with errors as in SPARQL. For a path, there are two cases: no node, and the least node, which is
  an error unless the number of nodes is one. If the path starts from another expression,
  that is evaluated first, and a start that is an error makes the path one. A path without a step leads to a node without statements by the
  first case. The cases of all arguments multiply, so an expression with many parts
  can need more rules than the limit, and is refused. Only the whole expression has a check. What is still refused as an argument is a
  `shnex:concat` whose length depends on the data, and a condition or a `shnex:count` with a part that fails for some nodes only.
- **`uuid`, `struuid` and `bnode` without an argument** make a new term. An expression is evaluated once for a focus node, and the
  engine makes a new term for each match of what stands before it in a rule. So the new terms stand first, straight after the focus node, and
  a condition with several matches does not make more. Each has a variable, as a calculation can be in a rule several times, for its value and for
  whether it is an error. If an expression becomes several rules, all have its new terms in the same order, up to the last one that the
  rule uses. The place in the rule is a part of what makes a term, so a term is the same in all of them, and two are never one.
  A check does the same with its queries for an expression. To find out whether an expression gives several nodes, it is translated a second
  time. That has other variables, but the same new terms, or else a new term with a `*` path from it would be two nodes.
- **Calls of functions of the shapes graph** put the body in their place, with the arguments as constants or variables. The body is
  evaluated once for the same arguments, and each later call has the same patterns and variables. So equal parts of a rule, equal
  rules and equal checks are recognized and kept once, and calls inside calls do not multiply them. Checks of two functions stay apart, as
  the error names the function. A body with `UUID`, `STRUUID` or `BNODE` is evaluated for each call, as each makes a new term.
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

## Repeated paths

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

A release build of the command, reading the file and writing the facts, with no named rules:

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

## Queries that become no rules

Rules cannot say `OPTIONAL`, `UNION`, `ORDER BY` and some other parts of SPARQL. The evaluator
of [queries in shapes](shacl-validation.md#queries-run-once-for-all-focus-nodes) evaluates a query with such a part. The rest of the program does not know the difference:

1. The query is translated first. Only if no rules say the same, it is one for the evaluator. If that cannot run it
   either, the rules are refused with the reason and the place.
2. Each triple of its template becomes a rule with one premise: a relation with the terms that differ between the
   solutions. What the template names itself stays in the conclusion of the rule. So the rest of the program sees what the rule can conclude,
   and `sh:tempTriple` works as in any rule.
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

So the number of rounds decides. A layer of its own avoids most of the cost, if the rule feeds no other. The
[guide](../cli.md#queries-that-take-more-time) names the parts of SPARQL that do this.

## Facts that are no result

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
such facts has no draft.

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

## How it is verified

- All 48 W3C tests for SHACL Inference Rules pass. The development dependency `shacl-conformance` has them, asks the questions and
  judges the answers. A case that expects a failure passes only if the engine refuses the rules, and not if it lacks something or
  reaches a limit.
- Random rule sets infer the same as a literal reading of the draft, which runs each query for each target node in each round with
  another SPARQL engine. [Conformance and testing](../conformance.md) has the numbers, also for triple rules and temporary facts.
- The translated rules and the evaluator of queries are compared with each other, as [described above](#queries-that-become-no-rules).
