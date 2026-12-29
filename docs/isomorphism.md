---
title: Are two graphs the same?
permalink: /isomorphism/
parent: Rust library
nav_order: 8
grapharch:
  subject: urn:inference-engine:docs:isomorphism
---
# Are two graphs the same?

Two graphs can say exactly the same and still look different, because blank nodes have no fixed names.
`graph_analysis::isomorphism::IsomorphismFinder` finds out whether you can rename the blank nodes of one
graph so that it becomes the other. The official name for this is graph isomorphism.

- `graph_isomorphic` compares two graphs.
- `dataset_isomorphic` compares two complete datasets, with the names of all graphs. A graph without triples
  counts, and is not the same as a graph that is missing.

Apart from blank nodes, everything has to be exactly the same: `1` and `01` are different. It adds no facts,
and it does not tell you whether one graph [follows from the other](rdfs-ground.md).

Choose `IdentityModel::Rdf11` or `IdentityModel::Rdf12`. RDF 1.1 has no triple terms, so a graph with one is
an error there.

## It can take very long

It tries every way to match the blank nodes, until one fits. That always gives the right answer, but the
number of ways grows very fast with the number of blank nodes. Set limits for the number of steps, the bytes
to compare and the depth of triple terms. If a limit is reached you get an error, and never "not the same".

If the two sides do not have the same number of blank nodes, the answer is no at once. The order of triples,
and triples that are there twice, make no difference.

## What you implement

- **`DatasetSnapshot`** gives the graphs and their triples, through `TripleSource`. List every named graph,
  also those without triples. The data must not change during the call.
- **`IdentityBridge`** compares names and literals of the two sides, which can use different types. Compare
  the complete values: equal hashes are not enough. It is told how many bytes it can still read. It must stop
  before it goes over that, and say how many it used. Read a value to the end, also when you already know
  that it differs, so that a read error is not missed.
- **`IsomorphismScratch`** stores which blank node goes with which. This can be a lot, so it must be able to
  go to disk. Always write both directions together.

If a call fails, start again with a new scratch. If cleaning up fails, you get no answer but the error
`IsomorphismError::Cleanup`, which also has the first error. If you drop the future, your own code has to end
the transaction.

[Isomorphism search](design/graph-analysis.md#isomorphism-search) explains why the answer is always right.
