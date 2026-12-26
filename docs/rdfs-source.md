---
title: Source preparation
permalink: /rdfs-source/
parent: Rust library
nav_order: 1
grapharch:
  subject: urn:inference-engine:docs:rdfs-source
---
# Source preparation

This is the first step if you want to know whether a graph follows from your data under RDFS.
`reasoning::Rdfs12Source` makes your data ready: it checks the literals and adds the facts that you need
before you can look at a question. The next step is the [context for a question](rdfs-context.md).

Do you want all facts that follow, without a question? Use [`Rdfs12Closure`](rdfs-subclass.md#the-complete-closure)
instead. This is only for Rust.

## What it does

1. **It checks every literal**, also inside triple terms. If one is wrong for its datatype, the result is
   `Conflicting`, and it stops here.
2. **It adds the facts that RDF and RDFS always state**, and blank nodes for classes that must have a member.
3. **It runs the rules in rounds** until a round adds nothing. A round also adds the types of literals and
   triple terms, and the facts about `rdf:_1`, `rdf:_2` and so on for those in your data.
4. **It looks for terms in two datatypes that share no values**, such as a text that is also a language
   string. If there is one, the result is `Conflicting`.

| Result | What it means |
| --- | --- |
| `Prepared` | All steps are done, and no problem of these kinds was found. There can still be other contradictions. |
| `Conflicting` | A literal is wrong, or a term is in two datatypes that share no values. You get the details. Do not use the facts. |
| An error | A read failed, a limit was reached or the call was cancelled. Throw away everything, also the problems found so far. |

Only `xsd:string`, `rdf:langString` and `rdf:dirLangString` are checked. An `xsd:string` is wrong if it has a
character that XML 1.1 does not allow. Text with a language or direction is never wrong. Literals of other
datatypes are not looked at. See
[RDF 1.2 Semantics, section 7.1](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/#D_interpretations).

## What you implement

- **`ReasoningStore`**, `Rdf12WitnessStore` and `Rdf12TripleTermStore`, for the facts, the new blank nodes and
  triple terms. [Rule sets](rdfs-subclass.md#database-adapter) explains the first one.
- **`LiteralTermAccess`** reads literals.
- **`Rdf12ContainerAccess`** says whether an IRI is one of `rdf:_1`, `rdf:_2` and so on. You can lend it your
  text, so there is no need to copy it.
- **`Rdf12SourceDiagnosticSink`** receives the problems. `IllTypedLiteral` has the literal, where it is, its
  size and what is wrong. `DatatypeConflict` has the two facts that do not go together. If the sink fails, the
  whole call fails.

Some rules for your storage:

- Your own facts must not change during the call. Each round sees the facts as they were at its start.
- A term keeps the same key all the time. You can add new terms.
- If you cannot read a term, return an error. Never say that it is not there or that it is not a literal.
- Keep facts that are not valid RDF, such as one with a literal as its subject. Later rules need them.
- A triple inside a triple term is not a fact. Do not add it.

## Limits

`Rdfs12SourceConfig` has no default values, so you have to choose each of them:

| Setting | Limits |
| --- | --- |
| `axioms` | Facts added from the standard, in all rounds together. |
| `rounds` | Rounds, with the last one, which adds nothing. |
| `structural` | The rules in each round. |
| `traversal` | How deep and how far it looks into triple terms. |
| `inspection` | Literals, problems and bytes in step 1. The same literal in two places counts twice. |
| `literals` | Literals, new facts and bytes in each round. |
| `propositions` | The check of one triple term. |
| `conflicts` | Step 4. |
| `iri_bytes` | The text of one name such as `rdf:_1`. |

The numbers in the report include step 1 and every round. Your storage also needs its own limits for the
whole call.

[The tests](../tests/rdfs_source.rs) have a complete example, with a small storage in memory.
[More tests](../tests/source_literal_consistency.rs) are about wrong literals.
