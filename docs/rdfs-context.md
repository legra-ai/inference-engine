---
title: Context for a question
permalink: /rdfs-context/
parent: Rust library
nav_order: 2
grapharch:
  subject: urn:inference-engine:docs:rdfs-context
---
# Context for a question

RDFS always states some facts, and there is no end to them: `rdf:_1`, `rdf:_2` and so on each have their own.
So before you can ask whether a graph follows from your data, you need the ones that matter for that
question. `reasoning::Rdfs12Context` adds them. Here the *source* is your data, and the *target* is the graph
you ask about.

This is only for Rust. If you want all facts without a question, use
[`Rdfs12Closure`](rdfs-subclass.md#the-complete-closure).

## What it does

1. It runs [source preparation](rdfs-source.md) on your data. If that finds a problem, the result is
   `SourceConflicting`, and the target is not looked at.
2. It adds the facts about each `rdf:_1`, `rdf:_2` and so on in the target.
3. It checks the literals of the target, and adds their types.
4. It adds that the terms of the target are resources.
5. It runs the fourteen rules of `rdfs-core`.

Some things it does not do, because that would give wrong proofs:

- **It does not add the target to your data.** Nothing in the target is taken as true.
- **It does not say that a term is a property** because the target uses it as one.
- **It does not say that a triple term of the target is a resource.** Such a term may not mean anything if its
  middle part is not a property. The report counts them in `deferred_triple_terms`, and
  [the next step](rdfs-targets.md) handles them.

`Prepared { source, target }` says that all steps are done. It is not an answer to your question. If the
target now matches, it follows. If it does not match, you still do not know.
[Does one graph follow from another?](rdfs-ground.md) can answer with no.

## What you implement

You need the same as for [source preparation](rdfs-source.md#what-you-implement), and the target as a graph that
does not change. A blank node in the target is never one of your data, also if they have the same label.
Source, target and storage use the same keys for terms.

If anything fails, throw away all new facts. A wrong literal in the target is an error about the target. It does
not mean that your data has a contradiction, or that the target does not follow.

This step does not publish anything. Keep the new facts apart from your data, with the question they were made
for, because they may not be useful for another one.

## Limits

`Rdfs12ContextConfig` has two parts, without default values. `source` has the limits of
[source preparation](rdfs-source.md#limits). `target` is an `Rdfs12TargetConfig`:

| Setting | Limits |
| --- | --- |
| `axioms` | Facts added for `rdf:_1` and so on. |
| `traversal` | How deep and how far it looks into triple terms. It reads the target three times, and this limits each time. |
| `literals` | Literals, new facts and bytes. |
| `structural` | The rules, and the facts of step 4. |
| `iri_bytes` | The text of names such as `rdf:_1`. |

[The tests](../tests/rdfs_context.rs) have examples, also of proofs that would be wrong.
[Conformance and testing](conformance.md) has the results.
