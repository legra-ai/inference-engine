---
title: Running SPARQL 1.2 RL rules
permalink: /architecture/running-sparql-rl-rules/
nav_order: 37
grapharch:
  subject: urn:inference-engine:docs:running-sparql-rl-rules
---
# ADR 0023: Running SPARQL 1.2 RL rules

Status: Accepted. Slice 1 is implemented; the table below has the others.

## Context

[ADR 0018](0018-sparql-rl-front-end.md) reads a rule file, orders its rules into layers and
translates them to Datalog. This decision is how the engine runs the result: alone, and
together with the named rule sets, `rdfs`, `owl-equality` and the others.

It covers the whole language, so that no part has to be built twice, and adds it in six
slices:

| Slice | What it adds | State |
| --- | --- | --- |
| 1 | Positive rules: patterns, paths, triple terms, `DATA`, heads with several triples | Implemented |
| 2 | `NOT` | Planned |
| 3 | `FILTER` and `SET` | Planned |
| 4 | Rules that run once; new blank nodes and triple terms | Planned |
| 5 | `GROUP` | Planned |
| 6 | `GROUND` | Planned |

Sections marked with a later slice say what it will do.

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

From slice 4 on a layer has two steps. First, each of its rules that run once goes over the
facts one time. Then its other rules run until they find nothing new.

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

**Slice 2, negation.** The specification gives an order in which a `NOT` reads only complete
facts. Named rules break this order: `rdfs9` can conclude any `rdf:type`, so a conclusion of a
late layer can bring a fact that an earlier `NOT` has already found to be absent. No order of the
rules avoids that, and refusing each `NOT` in a run with `rdfs` would refuse useful rules. So:

- The rules of earlier layers stay in the fixpoint of the later ones, since a named rule can bring
  them new premises.
- When all layers are done, the run looks for solutions that it used and that a fact added
  later would have excluded. If there is one, the run fails, and names the rule, its line and the
  fact. A result that does not fail is one in which every `NOT` is true.

The same check covers equality, since a merge can make a pattern match, and groups, whose
solutions must not change after they were counted. Without named rules it finds nothing and
is left out.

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

**Slices 2 and 5, relations of the translation.** A `NOT` or `GROUP` can need a relation that only
the program knows. With one or two positions it is one row. With more, each of its rows
gets an entry in the dictionary, like a triple term, and has one row for each position. Equal
rows are then one entry, and no second kind of storage is needed.

**Slice 6, the base graph.** `GROUND` reads the rows of the input. These are runs of their own
already, before the facts of `DATA` blocks are stated.

### Values and new terms

- **Slice 3.** `FILTER` and `SET` are calculated for groups of matches, whose texts are read
  together. A solution without a value, because of an error, is dropped. A calculated literal goes
  into the dictionary in its canonical form.
- **Slice 4.** A new blank node belongs to one rule and one solution, and gets its label from
  them. The order of the input then changes no more than labels. New triple terms go into the
  dictionary, with their four rows. Only rules that run once make new terms, so
  every run ends.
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
- Whoever combines `NOT` with named rules can get an error that depends on the data. The message
  has to say which rule to move out of the way.
