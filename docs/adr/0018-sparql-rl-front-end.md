---
title: SPARQL 1.2 RL front end
permalink: /architecture/sparql-rl-front-end/
nav_order: 32
grapharch:
  subject: urn:inference-engine:docs:sparql-rl-front-end
---
# ADR 0018: SPARQL 1.2 RL front end

Status: Accepted. Implemented. [ADR 0023](0023-running-sparql-rl-rules.md) decides how the
rules run.

## Context

After OWL 2 RL the engine will run SPARQL 1.2 RL rules, and after that SHACL 1.2
rules. All rules have one form, a Datalog program of `datalog-structural-model`
([ADR 0016](0016-one-rule-program-form.md)). Rules from users come as text, can
come from anyone, and need messages that help to correct them.

The language is a working draft with a test suite. None of the crates that this one
depends on reads it, or the parts of SPARQL 1.2 in it.

## Decision

### The draft is pinned

The code follows the Working Draft of 14 December 2026 and the grammar and tests of
revision `4b7656a19d161089b94f31fe66eaf0519ac6ba9b` of the W3C `data-shapes`
repository. The rule files, manifests, data and results of the suite are stored with the tests,
unchanged, with a hash of each file. A newer draft is a
change of its own that replaces both.

### SPARQL syntax and rules are separate

`src/sparql_syntax` has what the language shares with SPARQL 1.2: tokens, terms and
triple terms, triple patterns, the paths `/` and `^`, prefixes, expressions and
aggregate calls. It does not depend on anything about rules, so it can become a
crate without a new design. The module is private; `sparql_rl` exports the few of its
types that its own errors and options contain.

`src/sparql_rl` has the rest: rules, data blocks, `NOT`, `GROUND`, `SET`, `GROUP`,
`IMPORTS`, the checks, the layers and the translation. The syntax tree of a rule set is
private as well. Only the parser makes one, so everything after it can rely on the
limits.

### The parser is written by hand

It is a recursive descent parser with one token of lookahead, which the grammar
allows. It writes out shorthand while it reads: collections, blank node property
lists, reifiers and annotations as RDF 1.2 Turtle defines them, and paths as the
specification says.

It counts nesting, and for operators the height of the tree, because a long sum is a
deep tree without a parenthesis. A list of `||` or `&&` is one node. It also counts the
bytes of all terms after prefixes and lists are written out, because a short text can
stand for a very large one.

### The checks follow the definitions

- **Well-formedness** goes through a rule once and keeps the sets *in-scope* and
  *in-use* of the specification.
- **Dependencies** unify a pattern with a template. A blank node is a variable in a
  pattern and a term of its own in a template. A predicate has to be an IRI. A literal
  can be a subject, since the grammar allows it. An index by predicate and object
  avoids most comparisons, and a limit bounds the others.
- **Layers** come from the strongly connected components of the dependencies. Each rule
  gets the lowest layer that it can have, as in the algorithm of the specification. If
  there is no order, the error names the rules of one circle.

`IMPORTS` can be read, but the check refuses it, as the specification requires of a
processor without support for it.

### The translation keeps the order of the layers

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

What the Datalog model cannot say, or says with another meaning, is an error:

- its `NOW` can differ between solutions, but here it is one instant for the whole run;
- its `BNODE` with an argument gives one node for the whole run, but here one for each
  solution;
- it has no functions for base directions;
- a `NOT` becomes a rule of its own, which can make a rule that depends on itself
  impossible to order although the specification allows it.

### Where the draft is not clear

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

## Consequences

- Users get messages about mistakes in a rule file before anything runs.
- The engine can add parts of the language one after the other, since the translation is
  complete and says for each rule what it needs.
