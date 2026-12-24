---
title: Forward and backward chaining
description: Two moments to work out what follows from your data, and what each of them costs.
permalink: /guides/forward-and-backward/
parent: Guides
nav_order: 3
grapharch:
  subject: urn:inference-engine:docs:forward-and-backward
---
# Forward and backward chaining

There are two moments to work out what follows from your data: before anyone asks, or when
someone asks. The first is called forward chaining, the second backward chaining.

The inference-engine command does forward chaining.

## One question, two ways

A valve is part of a pump, the pump is part of an engine, and the engine is part of a ship. Is
the valve part of the ship?

**Forward chaining starts from the facts.** The valve is part of the pump and the pump is part
of the engine, so the valve is part of the engine. It goes on like that until nothing new
follows, and stores each new fact. When the question comes, the answer is already there.

**Backward chaining starts from the question.** What would make the valve part of the ship? The
valve is part of the pump, so it is enough that the pump is part of the ship. The pump is part of
the engine, and the engine is part of the ship. So the answer is yes. It only looks at what this
question needs, and it does not have to store anything.

Used with the same rules, and both run to the end, the two give the same answers.

## See forward chaining at work

`ship.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

ex:partOf a owl:TransitiveProperty .
ex:Valve ex:partOf ex:Pump .
ex:Pump ex:partOf ex:Engine .
ex:Engine ex:partOf ex:Ship .
```

```sh
inference-engine ship.ttl --rules owl-relational --emit inferred --no-metadata
```

```turtle
ex:Valve ex:partOf ex:Engine .
ex:Pump ex:partOf ex:Ship .
ex:Valve ex:partOf ex:Ship .
```

Nobody asked about the pump, but that fact is there too.

## What each one costs

| | Forward chaining | Backward chaining |
| --- | --- | --- |
| When the work is done | Once, before the questions | Again for each question |
| A question | Is a plain search | Also has to do the reasoning |
| Extra storage | Room for the new facts | Little or none |
| When the data changes | The new facts have to be brought up to date | The next question sees the change |
| Which tools can use it | Any tool that reads RDF | Only a system that reasons while it searches |

Forward chaining fits data that is read more often than it changes, and results that you want to
check, share or load somewhere else. Backward chaining fits data that changes all the time, or
large data of which only a small part is ever asked for. Some systems combine the two.

## What this means for you

- **The result is ordinary data.** Load it into any RDF database or library. That tool does not
  need to know any rules.
- **Run the command again when your data changes.** It starts from your files each time. This also
  removes facts that no longer follow, as long as you start from your own files and not from an
  earlier result.
- **The output is larger than the input.** [Choose the rules](choose-rules.md) to get only the
  facts you need, and use `--emit inferred` to keep them in a separate file.

## Other names

Storing all facts that follow is also called *materialization*, and the complete result is
the *closure*. Backward chaining is also called *goal-driven* or *query-time* reasoning. Some
systems do it by rewriting the question instead of the data.
