---
title: N3 rules
permalink: /architecture/n3-rules/
nav_order: 41
grapharch:
  subject: urn:inference-engine:docs:n3-rules-design
---
# ADR 0027: N3 rules

## Context

[Notation3](https://w3c-cg.github.io/N3/spec/) (N3) is Turtle with rules. Here is one with the facts that it is about:

```text
:ann :parent :bob . :bob :parent :cat .
{ ?x :parent ?y . ?y :parent ?z } => { ?x :grandparent ?z } .
```

People have rule files in it, written for reasoners such as cwm and EYE. N3 is more than rules: files can treat rules and sets of triples as data, and
EYE alone has over 300 built-in functions. Many files need none of that, and could run together with OWL 2 RL.

## Decision

**N3 is a way in for rules that exist, not a second main language.** The engine runs simple rule files completely, and is no complete N3 reasoner. New
rules are better written in [SPARQL 1.2 RL](0023-running-sparql-rl-rules.md).

### N3 becomes SPARQL RL

The crate [rdf-n3-codec](https://legra-ai.github.io/rdf-n3-codec/docs/design/) reads the file. Its rules become the internal rule set of SPARQL RL, which
[SHACL rules](0026-shacl-inference-rules.md) become too. The checks, the layers, the limits, the messages and the run with named rules are shared. There
is no second evaluator.

The engine reads:

- facts, and rules in both directions, `=>` and `<=`, with variables, blank nodes and constant lists. All conclusions of a `<=` rule are made, also if
  nothing asks for them;
- the arithmetic, comparisons and text functions that SPARQL has too. They follow the N3 specification. Where SPARQL gives a different result, the
  built-in is adapted or refused.

### A file runs completely or not at all

Everything is read and checked before the run opens an output. The first part that the engine cannot run ends the command, with its name, file and position. These
are such parts:

- **An unknown name in the namespace of a built-in.** Read as an ordinary property, it would match nothing and say nothing.
- **A formula that is data.** `:ann :says { :bob a :Spy }` does not say that Bob is a spy. The triples of a formula are never read as facts.
- **A rule that makes a node and depends on its own conclusion**, as such a rule can go on without end. The layers of SPARQL RL refuse it.
- **A variable that is only in the conclusion**, as tools disagree about it.
- Rules that make or read rules, access to files or the web such as `log:semantics`, built-ins that only EYE has, and searches that calculate from their own
  conclusions.

### Rule files and inputs

An N3 file can be named as a rule file, and then works like a file in SPARQL RL. It can also be an input. Its facts are then read as input, and its rules run together with the
default rules, as SHACL rules among the inputs do. One has to name a file to run its rules, so no other option guards this.

## Alternatives

- **Straight to Datalog.** This needs checks of its own for safety, layers and new nodes, which the SPARQL RL form has.
- **A limit for rules that make nodes**, instead of a refusal. It runs more files, but the result depends on where the limit is.
- **Only a converter from N3 to `.srl` files.** It needs the same translation, so it can only be an addition.
- **Do nothing.** Rules in N3 then have to be rewritten by hand to run together with OWL 2 RL and the reports of this engine.

## Consequences

- The engine has one more dependency, `rdf-n3-codec`, which has to say where each item of a file is.
- Some rules that would end are refused. The common case is a rule that reads lists and makes them too, since a list is a chain of blank nodes.
- Files with RDF 1.2 triple terms in N3 are refused, as the codec refuses them.

[Design](../design/n3.md) explains the translation.
