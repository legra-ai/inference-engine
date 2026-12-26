---
title: Triple terms in a question
permalink: /rdfs-targets/
parent: Rust library
nav_order: 3
grapharch:
  subject: urn:inference-engine:docs:rdfs-targets
---
# Triple terms in a question

RDF 1.2 can use a triple as a term, as in "Ann says that Bob works for Acme". RDFS says that such a triple term
is an `rdfs:Proposition`, if its parts have the right types. To prove a question with triple terms, the engine
first has to find out which ones matter. `reasoning::Rdf12TargetConstructor` does that.

Run it after the [context for a question](rdfs-context.md), and only if that gave `Prepared`. The
[complete closure](rdfs-subclass.md#the-complete-closure) does not need it.

## What it does

1. It looks for all ways to match a part of the target with your data. Matching nothing is one of them.
2. For each way, it fills in the blank nodes of the triple terms in the target. A blank node without a value gets
   `rdf:type`.
3. It checks each triple term that comes out: its subject and object have to be resources, and its middle part a
   property. If so, it adds that the term is a proposition.

It does not say that the triple inside the term is true, or that the target is. Facts that it adds are not used in
the same run.

To answer a question, run this, then the rules of `rdfs-core`, and then see whether the complete target matches.
Sometimes you need to do that twice, when one triple term is inside another. If the target matches, it follows.
If not, you do not know: a further run could still find something. Do not repeat this without a limit, as terms
can keep getting deeper.

## Limits and errors

`TargetConstructionLimits::new` takes four limits:

| Limit | What it is about |
| --- | --- |
| `EntailmentLimits` | Matching: the triples of the target, the blank nodes and the total work. |
| `PropositionLimits` | Checked terms and new facts, for the whole run. |
| `slots` | Parts of triple terms that wait to be filled in. |
| `work` | Steps to fill in triple terms. |

You always need a limit for the work: the number of ways to match grows very fast, also for a small target. Your
storage needs limits of its own too, also for how deep triple terms can be.

If anything fails, throw away all new facts. No error, and no run that adds nothing, means that the target does
not follow.

`TargetConstructionReport` has the counts. Each new fact comes with `Evidence::Proposition`, which has the three
facts that it follows from.

## How it is tested

The 24 cases of `rdf-reasoning` use this together with the other steps. In 16 the target follows, and in 8 it does
not. Every "no" comes from [the procedures that can say no](rdfs-ground.md), and none from here.
