---
title: Check graphs before you use them
permalink: /set-admission/
parent: Rust library
nav_order: 9
grapharch:
  subject: urn:inference-engine:docs:set-admission
---
# Check graphs before you use them

Sometimes a dataset arrives in pieces, and the same named graph is in it twice.
`graph_analysis::admission::DatasetAdmission` puts the pieces together and tells you when they disagree:

- Triples that are there twice are stored once.
- If a named graph comes twice with exactly the same triples, that is fine.
- If it comes twice with different triples, you get an error. The graphs are never merged, and it never
  picks one of the two.

A named graph without triples counts too. It can come twice, but it conflicts with a graph of the same name
that has triples.

"The same" means exactly the same terms. `1` and `01` are different here. So are two graphs that only differ
in the names of their blank nodes. To compare those, see [Are two graphs the same?](isomorphism.md)

## What you give it

- **The input**, `DatasetDeclarations`: one default graph, and a list of pairs of a name and a graph. Each
  graph is a `TripleSource`. The input must not change during the call.
- **A new, empty place for the result**, `DatasetSetStore`. It has indexes for the graph names and the
  triples, and for the triples that were seen again. These must be able to go to disk, as they grow with
  your data.

A plain list of quads is not enough as input. It does not say where one piece ends and the next begins,
so you cannot see that two pieces disagree.

If a graph comes again, each of its triples is looked up in the first one. If all are there and the numbers
are the same, the graphs are the same. No graph is held in memory for this.

## Limits and errors

`AdmissionLimits` limits the number of calls to your storage. Three calls are kept apart from the start, for
beginning, finishing and cleaning up. Your storage needs its own limits for memory and disk.

- You get a result only when everything was read. If two graphs disagree and a later read fails, you get
  the read error.
- If anything fails, the unfinished result is removed. If that fails as well, you get both errors.
- If you drop the future, your own code has to end the transaction.

When it succeeds, check that your input has not changed, and then publish the result in one step.
[Admission of graph declarations](design/graph-analysis.md#admission-of-graph-declarations) has the details.
