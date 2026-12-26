---
title: Forward and backward chaining
description: Two moments to work out what follows from your data, what each of them costs, and which databases do which.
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

## What databases do

Several RDF databases have reasoning built in. This is what their documentation said in December
2026 about answering your queries:

| Product | Forward | Backward | How |
| --- | :---: | :---: | --- |
| [Stardog](https://docs.stardog.com/inference-engine/) | – | ✓ | Rewrites each query. Only an [older option for `owl:sameAs`](https://docs.stardog.com/inference-engine/advanced-reasoning-features) stores results |
| [GraphDB](https://graphdb.ontotext.com/documentation/master/reasoning.html) | ✓ | – | Stores what follows when you load data, and keeps it up to date |
| [AllegroGraph](https://franz.com/agraph/support/documentation/materializer.html) | ✓ | ✓ | RDFS++ while it answers. OWL 2 RL with a command that stores the new facts |
| [Virtuoso Open Source](https://docs.openlinksw.com/virtuoso/rdfsparqlruleimpl/) | – | ✓ | Follows subclasses, subproperties and some of OWL while it answers |
| [Virtuoso, commercial](https://docs.openlinksw.com/virtuoso/rdfsparqlrule/) | – | ✓ | The same, and [rules of your own](https://community.openlinksw.com/t/vos-7-2-6-vs-vos-7-2-5-and-vos-vs-vee/1865) |
| [RDFox](https://docs.oxfordsemantic.tech/reasoning.html) | ✓ | – | Stores what follows, and updates it when data or rules change |
| [Legra](https://about.legra.ai/) | ✓ | ✓ | Stores what follows, and rewrites the query where that is not ready yet |
| [Apache Jena](https://jena.apache.org/documentation/inference/) | ✓ | ✓ | A Java library with a rule engine for each, and one that combines them |
| [Eclipse RDF4J](https://rdf4j.org/documentation/reference/configuration/) | ✓ | – | An optional layer that stores what follows from RDF Schema |
| [MarkLogic](https://docs.progress.com/bundle/marklogic-server-develop-with-semantic-graphs-12/page/topics/inferencing.html) | – | ✓ | Applies the sets of rules that you choose for a query or a database |
| [Oracle Database](https://docs.oracle.com/en/database/oracle/oracle-database/26/rdfrm/rdf-data-database.html) | ✓ | – | A command stores what follows in an inferred graph |
| [Altair Graph Lakehouse](https://help.altair.com/graphlakehouse/userdoc/inferences.htm) | ✓ | – | A command stores what follows in a graph that you name |

Legra comes from the makers of inference-engine and is still in development. Its row is our own
description.

A tick says that a product has this kind of reasoning, not which rules it knows. That differs a
lot, so check the documentation for the rules you need. Is something missing or no longer right?
[Tell us](https://github.com/legra-ai/inference-engine/issues).

## Add reasoning to a database that has none

Many other databases only find what you put in, such as
[Oxigraph](https://github.com/oxigraph/oxigraph) and
[Amazon Neptune](https://docs.aws.amazon.com/prescriptive-guidance/latest/semantic-layer-agentic-ai-ontology-reasoning-virtual-knowledge-graph/technology-tradeoffs-alternatives.html).
Run inference-engine before you load your data, and they find what follows from it too:

```sh
inference-engine ship.ttl --rules owl-relational --no-metadata -o complete.nq
```

```bash
oxigraph load --location ship-db --file complete.nq
```

Now ask what the valve is part of:

```sparql
PREFIX ex: <https://example.org/>
SELECT ?whole WHERE { ex:Valve ex:partOf ?whole }
```

```text
<https://example.org/Pump>
<https://example.org/Engine>
<https://example.org/Ship>
```

With only `ship.ttl` loaded, the answer is just the pump.

This works for data that you load in batches. The database does not reason about what you change in
it later. So change your own files, run the command again, and load the result into an empty
database. Otherwise facts that no longer follow stay behind.

## Other names

Storing all facts that follow is also called *materialization*, and the complete result is
the *closure*. Backward chaining is also called *goal-driven* or *query-time* reasoning. Some
systems do it by rewriting the question instead of the data.
