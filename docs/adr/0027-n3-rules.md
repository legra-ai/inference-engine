---
title: N3 rules
permalink: /architecture/n3-rules/
nav_order: 41
grapharch:
  subject: urn:inference-engine:docs:n3-rules-design
---
# ADR 0027: N3 rules

Status: Accepted. Nothing is implemented yet.

## Context

[Notation3](https://w3c-cg.github.io/N3/spec/) (N3) is Turtle with rules. Here is one with the facts
that it is about:

```text
:ann :parent :bob . :bob :parent :cat .
{ ?x :parent ?y . ?y :parent ?z } => { ?x :grandparent ?z } .
```

People have rule files in it, written for reasoners such as cwm and EYE. This decision is how the engine
could run such files. The crate [rdf-n3-codec](https://legra-ai.github.io/rdf-n3-codec/docs/design/) reads them.

**N3 is a way in for rules that exist, not a second main language.** New rules are better written in
[SPARQL 1.2 RL](0023-running-sparql-rl-rules.md), which has the documentation and all features.

### What real files need

N3 is more than rules. EYE alone lists over 300 built-in functions, and rules can treat other rules
and sets of triples as data. A count over two public collections shows how much of this files
use. It leaves out proofs, results and files that are only queries.

| Rule files | EYE's examples | N3 Community Group |
| --- | --- | --- |
| All that the codec reads | 225 | 523 |
| Only variables, facts and plain rules: could run after slice 1 | 42 | 108 |
| Arithmetic, comparisons and text functions too: after slice 2 | 13 | 51 |
| New nodes in conclusions too: after slices 1 and 2 | 11 | 32 |
| Need more | 159 | 332 |

In the last row, the most common reasons are built-ins that only EYE has (79 and 105 files), `{ … }` inside
a premise (65 and 144) and new lists in a conclusion (66 and 90). A file can have several.

- "Could run" is an upper limit. The count looks at one rule at a time, and not at how rules depend on
  each other.
- These are test and example collections. They show off the language, so files in daily use are
  probably simpler. We have none of those to count.
- Many of the simple files state RDFS and OWL in rules, which `--rules owl2-rl` has already.

So a small first step runs simple rule files completely. It does not make the engine a
complete N3 reasoner.

## Decision

### Translate to SPARQL RL, not straight to Datalog

An N3 file becomes the same internal rule set that SPARQL RL and
[SHACL rules](0026-shacl-inference-rules.md) become. From there all is shared: the checks, the layers,
the run together with RDFS and OWL 2 RL, the limits and the messages. There is no second evaluator.

| In N3 | Becomes |
| --- | --- |
| `{ A } => { B }` | `RULE { B } WHERE { A }` |
| `{ B } <= { A }` | The same. Other tools use such a rule only when it is asked for. The conclusions are the same, but here all of them are made. |
| Facts of the document, and `{ } => { B }` | `DATA` |
| `[ ]` or `_:x` in a premise | A variable of that premise |
| `[ ]` or `_:x` in a conclusion | A new blank node for each solution |
| A variable that is only in the conclusion | Refused, as tools disagree about it |
| `( 1 ?x ) math:sum ?y` | `SET` |
| `?x math:greaterThan 4` | `FILTER` |
| `?scope log:notIncludes { … }`, if nothing else uses `?scope` | `NOT` |

### A file runs completely or not at all

As with SPARQL RL, everything is read and checked before the run opens an output. The first part that
the engine cannot run ends the command, with its name, file and position. An unknown name in the namespace of a
built-in is such a part: read as an ordinary property, it would match nothing and say nothing.

### Rules that make new nodes without end are refused

`{ ?x a :Person } => { ?x :parent [ a :Person ] }` never ends. The layers of SPARQL RL refuse such a rule
already: a rule that makes a node may not depend on its own conclusion. So there is no new limit to
choose. This also refuses some rules that would end.

**Lists are the common case.** A list is a chain of blank nodes. If one rule reads lists and makes them too,
it is refused, even if no list that it makes is one that it reads. That holds for SPARQL RL as well. A
finer check comes with slice 3.

### Formulas that are data are refused

`:ann :says { :bob a :Spy }` is a fact about the formula, and not that Bob is a spy. The engine
has no term for a formula, so the file is refused. Its triples are never read as facts.

### On the command line

```sh
inference-engine data.ttl --rules family.n3
inference-engine family.n3
```

- **`--rules family.n3`** works like a `.srl` file. It replaces the default rules, and
  `--rules owl2-rl,family.n3` has both.
- **`family.n3` as an input** has its facts read as input, and its rules run together with
  the default rules, as SHACL rules among the inputs do. To run N3 rules from a stranger, one has to
  name the file, so no other option guards this.

### Slices

| Slice | What it adds |
| --- | --- |
| 1 | Rules with variables, blank nodes and constant lists, and facts, with `--rules`. All else is refused. |
| 2 | N3 files as inputs. Arithmetic, comparisons and text functions that SPARQL has too: `math:sum`, `math:greaterThan`, `string:concatenation`, `log:equalTo` and others. |
| 3 | `log:notIncludes` about the whole document, `log:collectAllIn` with a count or sum, and the finer check for lists |
| 4 | `{ … } => false` as a violation in the report. `@forAll` and `@forSome` at the top of a document. |

Slices 1 and 2 are decided. Whether 3 and 4 follow is decided when people use the first two.

**Not planned:** rules that make or read rules, `log:semantics` and other access to files or the web,
built-ins that only EYE has, and searches such as puzzles, which need rules that calculate from their own
conclusions.

### Tests

- **The tests of the N3 Community Group.** 89 of them are for reasoners, with their expected results. By their
  built-ins, slices 1 and 2 could run up to 46.
  A list in the repository has the reason for each of the others, as for SHACL.
- **The published answers of EYE**, for the examples that a slice covers. The files have an MIT licence. The
  answers are the result of a query, so the test compares only what the query asks for.
- **The same rules in SPARQL RL.** Random rules are written in both languages and must give the same facts.

cwm is not a reference of its own: most tests of the Community Group come from it.

## Consequences

- The engine gets one more dependency, `rdf-n3-codec`. It is new (0.0.1).
- The codec has to say where each item is. Today it gives a position only for syntax errors, and
  the messages above need one for valid N3 too.
- A few files use RDF 1.2 triple terms in N3, which the codec refuses.
- Built-ins follow the N3 specification. Where SPARQL gives a different result for the same numbers or
  texts, the built-in is adapted or refused.

## Alternatives

- **Straight to Datalog.** It needs its own checks for safety, layers and new nodes, which the SPARQL RL
  form has.
- **A limit for rules that make nodes**, instead of a refusal. It runs more files, but the
  result depends on where the limit is.
- **Only a converter from N3 to `.srl` files.** People could then go on in SPARQL RL. It needs the same
  translation, so it can be added later.
- **Do nothing.** Rules in N3 then have to be rewritten by hand to run together with OWL 2 RL and
  the reports of this engine.
