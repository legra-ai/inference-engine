---
title: Running SPARQL 1.2 RL rules
permalink: /architecture/running-sparql-rl-rules/
nav_order: 37
grapharch:
  subject: urn:inference-engine:docs:running-sparql-rl-rules
---
# ADR 0023: Running SPARQL 1.2 RL rules

Status: Accepted. Slices 1 to 4 are implemented; the table below has the others.

## Context

[ADR 0018](0018-sparql-rl-front-end.md) reads a rule file, orders its rules into layers and
translates them to Datalog. This decision is how the engine runs the result: alone, and
together with the named rule sets, `rdfs`, `owl-equality` and the others.

It covers the whole language, so that no part has to be built twice, and adds it in six
slices:

| Slice | What it adds | State |
| --- | --- | --- |
| 1 | Positive rules: patterns, paths, triple terms, `DATA`, heads with several triples | Implemented |
| 2 | `NOT` | Implemented |
| 3 | `FILTER` and `SET` | Implemented |
| 4 | Rules that run once; new blank nodes and triple terms | Implemented |
| 5 | `GROUP` | Implemented |
| 6 | `GROUND` | Implemented |

## Decision

### A file runs completely or not at all

All rule files are read, checked and translated before the run opens an output. The first
part of a rule that the engine cannot run ends the command with the file, the place, the rule and
the name of the part. Nothing is skipped.

Several files are one rule set, as if one imported the others. They are layered together. A
blank node label of a `DATA` block belongs to its own file.

### One program, layer by layer

A rule set becomes one `RuleProgram` ([ADR 0016](0016-one-rule-program-form.md)). Its strata
are the layers, in order. The facts of its `DATA` blocks are stated first and are premises like
any other. A rule with several head triples becomes one rule for each of them, under the same
name.

A layer has two steps: first its rules that run once, and then its others. What a rule that runs once
reads is complete before its layer starts, so it finds each match one time and nothing has to
stop it. With named rules it can run again, for facts that they add later.

### Named rules share the fixpoint

`--rules owl2-rl,my-rules.srl` runs the named rules in every layer, together with the rules of
that layer. So a conclusion of either is a premise of the other. With equality, all rules read and
state representatives of equal terms ([ADR 0021](0021-equal-literal-values.md) says which
literals are equal): the constants of a rule file are replaced by their representatives, and a
rule runs again for the facts that a merge changes.

Terms that only the rules name are terms of the graph. RDFS types their literals and declares
their `rdf:_n` properties, as if the input had them. So the closure is complete, but it can also
have such a fact for a term that no rule concluded in the end.

What holds in every graph is computed with the named rules only. If a rule of a file concludes one
of these facts, it stays hidden like the others, and `--include-axioms` shows it.

A rule that states an ill-typed literal is refused in a run with `rdfs`. The closure would report
it once for each graph, although the mistake is in the rule.

**Negation.** The specification gives an order in which a `NOT` reads only complete
facts. Named rules break this order: `rdfs9` can conclude any `rdf:type`, so a conclusion of a
late layer can bring a fact that an earlier `NOT` has already found to be absent. No order of the
rules avoids that, and refusing each `NOT` in a run with `rdfs` would refuse useful rules. So:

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
- The command ends with status 1, as the rules of the user were not applied everywhere. A
  `--strict` run stops with an error.

For the check, each round writes down for which values a rule used a `NOT`. These rows are sorted,
kept once and spilled to disk like all others. At the end one pass looks up whether the `NOT` still
finds nothing for them, with terms that became equal replaced by their representatives. So the
check covers equality too, since a merge can make a pattern match. An executor without such
storage looks in each round for a new fact that excludes an earlier solution.

Without named rules the order of the layers holds, and nothing is written down or checked. From
slice 5 on, the check is also for groups, whose solutions must not change after they were counted.

### Where relations are stored

The graph is a set of sorted runs with rows of three numbers, and all joins read those. Other
relations use rows of the same form in runs of their own, so there is one way to join, sort,
spill to disk and rename equal terms.

**Triple terms.** A rule can look into a triple term. When some rule does, the run first writes
what each triple term of the graph is made of, at any depth: four rows, for the term's structure
and for its subject, predicate and object. They are found from both sides, so a pattern with a
known subject does not read all triple terms. The structure has a name of its own, which equality
does not touch. If two triple terms become equal, their components are not mixed. A component that
is equal to another term matches it, since triple terms are referentially transparent.

**Relations of the translation.** A `NOT` with several patterns, a filter, or a variable or triple term of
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

**Groups.** A `GROUP` becomes a rule of its own, whose relation has the keys and results of each
group. It runs once, in a stage before the rules that read it, when everything that it reads is
complete. Each worker writes a row for every match: the name of the group and of the solution,
and the values that the functions read. These are sorted, so equal solutions are one, and one pass
over them has one group at a time. So a group can have any number of solutions, also more
than fit in memory. The workers divide the pass, and what two of them have for one group is put
together.

- The rows of a finished group are one for each column, and stand beside those of the triple terms. So the
  joins of the engine read them as they do facts. No proof has them.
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

**The base graph.** `GROUND` reads the facts of the input, without those of `DATA` blocks and
conclusions. A graph notes them before anything is stated. They are the same sorted rows on disk or
in memory, so this takes no space. When terms become equal, these rows get the names of the
representatives, as all others do: what the input says about one name, it says about the term. Only
that can make a `NOT GROUND` wrong later, so the check at the end includes it. A store of a caller
does not say which facts are from the input, so the library's own executor refuses such rules.

### Values and new terms

- **`FILTER` and `SET`** are calculated for groups of matches, whose texts are read together, after
  the patterns of a rule and before its `NOT`s. A solution without a value, because of an error, is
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
- **Slice 5.** Solutions are sorted by the variables of `BY` and folded in one pass. An error in an
  aggregate drops its group. With equality, equal terms are counted once by `DISTINCT`.

### Graphs

Rules run in each graph by itself, as the named ones do. The facts of `DATA` blocks hold in every
graph that is reasoned over: the default graph if it has statements, and each named one. An
empty input is one empty default graph, so a rule file with only `DATA` has an output.

### Names in proofs and metadata

A proof names a rule by its position in the program: `RuleReference::Program`.
`ExecutableRuleSet::rule` gives the IRI of the rule, if it has one, and its line. A fact of a
`DATA` block has the reference `Data`. That a triple term has some components is part of the match
and no premise. The command keeps no proofs, as before.

The metadata describes each rule file as it does an input, by its checksum, with the media type
`application/sparql-rl` that the draft proposes. The file is a `prov:hadPlan` of the run, beside
the named sets, and not something that it `prov:used`.

### The command

A value of `--rules` is a file if it ends in `.srl` or has a folder in it. Such values and named
sets combine in any order, and any of them replaces the default. The bindings for Python and Node
pass the arguments on and so accept the same values.

## Consequences

- The library's own executor looks from a triple term to its components, never the other way. A
  caller's store has to answer what a term is made of (`TripleSource::triple_term`) and to resolve
  constants that are no IRIs (`ReasoningStore::resolve_constant`). One that cannot ends the run
  with an error.
- A run without rule files does what it did before.
- Whoever combines `NOT` with named rules can get a graph without the conclusions of the rule files,
  depending on the data. The finding says which rule and which facts it is about, and what to do.
- `Reasoner::run_with_representatives` refuses a `NOT`, since its stores do not say what a merge
  changes.
