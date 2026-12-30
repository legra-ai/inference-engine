---
title: SPARQL 1.2 RL rules
description: How rule files are read, checked, translated to Datalog and run, alone and together with named rules.
permalink: /design/sparql-rl/
parent: Design
nav_order: 14
grapharch:
  subject: urn:inference-engine:docs:sparql-rl-design
---
# SPARQL 1.2 RL rules

This page explains how rule files work inside. The rules that this has to follow are in
[ADR 0018](../adr/0018-sparql-rl-front-end.md) for reading them and in
[ADR 0023](../adr/0023-running-sparql-rl-rules.md) for running them. The guide
[SPARQL 1.2 RL rules](../sparql-rl.md) shows how to use them, and has the limits and what is not supported.

## The parser

This is a recursive descent parser with one token of lookahead, which the grammar
allows. It writes out shorthand while it reads: collections, blank node property
lists, reifiers and annotations as RDF 1.2 Turtle defines them, and paths as the
specification says.

It counts nesting, and for operators the height of the tree, because a long sum is a
deep tree without a parenthesis. A list of `||` or `&&` is one node. It also counts the
bytes of all terms after prefixes and lists are written out, because a short text can
stand for a very large one.

## The checks

- **Well-formedness** goes through a rule once and keeps the sets *in-scope* and
  *in-use* of the specification.
- **Dependencies** unify a pattern with a template. A blank node is a variable in a
  pattern and a term of its own in a template. A predicate has to be an IRI. A literal
  can be a subject, since the grammar allows it. An index by predicate and object
  avoids most comparisons, and a limit bounds the others.
- **Layers** come from the strongly connected components of the dependencies. Each rule
  gets the lowest layer that it can have, as in the algorithm of the specification. If
  there is no order, the error names the rules of one circle.

## The translation

Each layer becomes two programs: the rules that run once, and the rules that run until
they find nothing new. A rule becomes one Datalog rule with all its head triples.

| In the rule | In Datalog |
| --- | --- |
| Triple pattern | An atom of the relation for triples, or for `GROUND` of a relation with only the base graph |
| Path | Atoms with a new variable for each step |
| `FILTER` | A filter. If an operand has to be calculated, a Boolean binding and a filter on it, so that `\|\|` and `&&` handle errors as SPARQL defines |
| `SET` | A binding. A later pattern with the variable gets a new one and a `sameTerm` filter |
| `NOT` with one pattern, no variable of its own and no triple term | A negated atom |
| Other `NOT` | A negated relation with a rule of its own |
| `GROUP` | An aggregate. Without `BY` it has one group even without matches |
| Blank node in the head | A binding to a new blank node |

If a `NOT` or `GROUP` reads a variable that only the rest of the body gives a value, the
solutions so far become a relation of their own, which both continue from.

Two functions of the Datalog model have the meaning of SPARQL when the engine calculates them. `NOW` is one instant
for the whole run. `BNODE` with an argument gives one node for each text and solution, and not one for the whole run.

A `NOT` that becomes a rule of its own can make a rule that depends on itself impossible to order, although the specification
allows it. Such a rule is an error.

## Where the draft is not clear

The draft leaves these points open or says two things. Each has one reading here, until a later
draft decides it:

1. **Closed dependencies.** The definition of a dependency that needs a complete relation does not
   mention the patterns of a `GROUP`, but the algorithm for the layers includes them. They are
   included here: a group has to wait for all its solutions.
2. **Literals as subjects.** The grammar allows a literal as the subject of a pattern and of a
   head triple. Rules accept it, but no fact matches such a pattern or follows from such a head, as
   the draft evaluates rules over an RDF graph and RDF does not allow it. The same holds if a
   variable has a literal as its value, and for facts that `rdfs` or `owl2-rl` have about a literal.
3. **`COUNT(DISTINCT *)`.** It is not said whether variables that stand for blank nodes and for
   steps of a path count. They do here, as in SPARQL: solutions that differ only in such a variable are two.
   Inside of `^` they do not, as SPARQL 1.2, section 18.5, gives such a path only its two ends.
4. **Annotations on a path.** An annotation is about a triple, and a path other than a single
   predicate has none. This is an error here.
5. **Blank nodes of data blocks.** A label names one node in all `DATA` blocks of a text. In
   another text it names another node.
6. **The base for `IRI()`.** The base that holds where the call stands is used, also if a later
   `BASE` changes it. Without a base the argument has to be absolute.
7. **Unknown `VERSION` labels.** `VERSION` is a hint. Any label is accepted and changes nothing.
8. **An empty `GROUP` pattern.** `{ }` has one solution without variables, as in SPARQL, so
   `COUNT(*)` over it is 1. It is 0 for a pattern that does not match.
9. **A test that is never used.** In `eval2`, the entry `link-path-2` names the files of
   `link-path-1`, so no test runs `link-2-path.srl`. It is read, checked and translated here.

## The program and its layers

A rule set becomes one `RuleProgram` ([ADR 0016](../adr/0016-one-rule-program-form.md)). Its strata
are the layers, in order. The facts of its `DATA` blocks are stated first and are premises like
any other. A rule with several head triples becomes one rule for each of them, under the same
name.

A layer has two steps: first its rules that run once, and then its others. What a rule that runs once
reads is complete before its layer starts, so it finds each match one time and nothing has to
stop it. With named rules it can run again, for facts that they add later.

A negated premise is an anti-join: the sorted runs answer it with the same batched probes as positive premises.

## Together with named rules

With equality, all rules read and
state [representatives of equal terms](equality.md): the constants of a rule file are replaced by their representatives, and a
rule runs again for the facts that a merge changes.

Terms that only the rules name are terms of the graph. RDFS types their literals and declares
their `rdf:_n` properties, as if the input had them. So the closure is complete, but it can also
have such a fact for a term that no rule concluded in the end.

### Why a `NOT` is checked at the end

The specification gives an order in which a `NOT` reads only complete facts. Named rules break this order: `rdfs9` can conclude any
`rdf:type`, so a conclusion of a late layer can bring a fact that an earlier `NOT` has already found to be absent. No order of the
rules avoids that. So:

- The rules of earlier layers stay in the fixpoint of the later ones, since a named rule can bring
  them new premises.
- Within a layer, the rules without `NOT` finish before those with one start. So a `NOT` is
  evaluated as late as possible, and fewer graphs have the problem.
- When all layers are done, the run looks for solutions that it used and that a fact added
  later would have excluded. If there is none, every `NOT` is true in the result.
- If there is one, the graph is derived again from its statements, with the named rules alone. The
  inferred facts of such a run are held back until their graph is finished, and the findings of
  the first attempt are forgotten. A finding names the rule, its line and the facts. All rules of
  the files are left out and not only this one, as others can have used its conclusion. The next
  graph starts with all rules again. So one graph with a contradiction costs the others nothing.

For the check, each round writes down for which values a rule used a `NOT`. These rows are sorted,
kept once and spilled to disk like all others. At the end one pass looks up whether the `NOT` still
finds nothing for them, with terms that became equal replaced by their representatives. So the
check covers equality too, since a merge can make a pattern match. An executor without such
storage looks in each round for a new fact that excludes an earlier solution.

Without named rules the order of the layers holds, and nothing is written down or checked. The check
is also for [groups](#groups), whose solutions must not change after they were counted.

## Where relations are stored

The graph is a set of sorted runs with rows of three numbers, and all joins read those. Other
relations use rows of the same form in runs of their own, so there is one way to join, sort,
spill to disk and rename equal terms.

### Triple terms

A rule can look into a triple term. When some rule does, the run first writes
what each triple term of the graph is made of, at any depth: four rows, for the term's structure
and for its subject, predicate and object. They are found from both sides, so a pattern with a
known subject does not read all triple terms. The structure has a name of its own, which equality
does not touch. If two triple terms become equal, their components are not mixed. A component that
is equal to another term matches it, since triple terms are referentially transparent.

### Relations of the translation

A `NOT` with several patterns, a filter, or a variable or triple term of
its own, needs a relation that only the program knows. It has the values from outside for which the
inside matches, and its rules run first in each round. A row has the relation and a name for the
values. Up to two values are their own name. More of them are named by 80 bits of two keyed hashes,
as the dictionary identifies texts. So each worker names a row by itself, and nothing has
to be looked up. No proof has these rows, and they do not count as inferred. After a merge, the rules
make new rows for the facts that it changes. The old ones have names that nothing asks for
any more.

A filter inside a `NOT` can read a variable that only the outside gives a value. The translation then
gives the solutions of the outside a relation, which the inside starts from. The engine puts the
body of that relation where it is read, so no rows are kept for it. That part of the rule is
matched twice.

A store of a caller does not keep such rows. The executor then searches for a match of the inside
each time that it needs to know.

### Groups

A `GROUP` becomes a rule of its own, whose relation has the keys and results of each
group. It runs once, in a stage before the rules that read it, when everything that it reads is
complete. Each worker writes a row for every match: the name of the group and of the solution,
and the values that the functions read. These are sorted, so equal solutions are one, and one pass
over them has one group at a time. So a group can have any number of solutions, also more
than fit in memory. The workers divide the pass, and what two of them have for one group is put
together.

- The rows of a finished group are one for each column, and stand beside those of the triple terms. So the
  joins of the engine read them as they do facts. No proof has them.
- A rule can know several keys of the group that it looks for. It then starts with the column in which the fewest rows have the
  same value, by the first rows of each run. All groups can have the same first key, and each lookup would read all of them.
- Solutions are sorted by the variables of `BY`, and folded in one pass. An error in an aggregate drops its group. With equality,
  equal terms are counted once by `DISTINCT`.
- `SUM` adds exact decimals, and rounds only its result to the type that the values need. The
  solutions of a group have no order, and with floating point their order would show.
- SPARQL leaves the order of many terms open. `MIN` and `MAX` always take the same term: values that
  can be compared come by kind, and the text decides between the others.
- Together with named rules, a later fact can change a group. At the end the run calculates
  each such group again from all facts. If one is different, it is a finding, as for a `NOT`.
- The layers compare the terms in rules as RDF does. If one rule states `01` and a group asks for `1`,
  the first need not come before the second. With equality the two are one, so the
  run can have this finding. It is the same for `NOT`.
- The library's own executor refuses groups over a store of a caller, as it does calculations.

### The base graph

`GROUND` reads the facts of the input, without those of `DATA` blocks and
conclusions. A graph notes them before anything is stated. They are the same sorted rows on disk or
in memory, so this takes no space. When terms become equal, these rows get the names of the
representatives, as all others do: what the input says about one name, it says about the term. Only
that can make a `NOT GROUND` wrong later, so the check at the end includes it. A store of a caller
does not say which facts are from the input, so the library's own executor refuses such rules.

## Values and new terms

- **`FILTER` and `SET`** are calculated for groups of matches, whose texts are read together. A `FILTER`
  that needs no calculated value comes directly after the pattern that gives the last of its variables a
  value, so the patterns after it are read only for the matches that are left. A value that the next pattern or
  group has too is calculated before that one is read, which is then a lookup. After `SET (?k := …)`, each match reads the rows
  with its own `?k`, and not those of all matches. For this a rule can start with a pattern that has more rows than
  another one: up to eight times as many, or any number if a match would otherwise read all rows of a pattern. Such a value
  can be longer than the store allows, and a later pattern or `FILTER` can still drop the match. So only this match goes on without
  the value, which is calculated after the patterns. It ends the run only if the match is complete. Everything else
  that a rule calculates comes after its patterns and before its `NOT`s. A solution without a value, because of an error, is
  dropped. A calculated literal goes into the dictionary in its canonical form, and RDFS types it as
  it does one of the input. If a pattern also gives the variable of a `SET` a value, the two have to be
  the same term.
- **Calculated values and equality.** With equality, a calculated literal is looked up by its value
  among the literals of its graph, before a pattern or `NOT` reads it. So a calculated `5` is the `05`
  of the graph, in the same round. Two new literals with one value become equal at the end of the
  round, as others do. A calculation reads the text of the representative of equal terms, so `STR` of an
  IRI that equals another can give either name, but always the same one.
- **Endless rules.** The layers do not let a rule with `SET` depend on its own conclusions, so rule
  files alone always end. Named rules can lead a conclusion back to it. The limits then end the run.
- **A store of a caller** does not say what the texts of its terms are, so the library's own
  executor refuses rules with calculations.
- **New blank nodes and UUIDs.** They belong to a rule, a place in it, the graph, and the values that the
  patterns of the body found. The label is a hash of these, so every worker and every triple of the
  head gets the same node without asking, and a rule that runs again for a match makes no other
  one. A UUID also depends on a random number of the run. In a named graph a rule makes nodes of its
  own.
- **New triple terms** go into the dictionary. If a rule looks into triple terms, their four rows are
  added in the round that makes them, with the representatives of equal terms. Two triple terms
  with equal components stay two terms, as in the input: a pattern that looks into them matches
  both, and a variable that stands for the whole term does not join them.
- **Every run of rule files alone ends**, since only rules that run once make new terms.

## Graphs

Rules run in each graph by itself, as the named ones do. The facts of `DATA` blocks hold in every
graph that is reasoned over: the default graph if it has statements, and each named one. An
empty input is one empty default graph, so a rule file with only `DATA` has an output.

## Proofs and stores of a caller

A proof names a rule by its position in the program: `RuleReference::Program`.
`ExecutableRuleSet::rule` gives the IRI of the rule, if it has one, and its line. A fact of a
`DATA` block has the reference `Data`. That a triple term has some components is part of the match
and no premise. The command keeps no proofs.

The library's own executor looks from a triple term to its components, never the other way. A
caller's store has to answer what a term is made of (`TripleSource::triple_term`) and to resolve
constants that are no IRIs (`ReasoningStore::resolve_constant`). One that cannot ends the run
with an error.

`Reasoner::run_with_representatives` refuses a `NOT`, since its stores do not say what a merge changes.

## How it is verified

The W3C tests of the pinned revision run for reading and for evaluation. The suite is stored with the tests, with a hash of each
file. Generated rules, with and without `NOT`, are compared with an evaluation that tries every match. The guide has the
[list of the tests](../sparql-rl.md#how-it-is-tested).
