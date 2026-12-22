---
title: Graph and dataset isomorphism
permalink: /isomorphism/
parent: Rust library
nav_order: 8
grapharch:
  subject: urn:inference-engine:docs:isomorphism
---
# Graph and dataset isomorphism

`graph_analysis::isomorphism::IsomorphismFinder` answers whether an exact
blank-node renaming makes two selected graphs or complete datasets identical.
It finds a bijection, rather than accepting a supplied certificate or treating
an entailment homomorphism as isomorphism. This operation does not compare
datatype values, infer facts or produce canonical RDF encodings.

Select `IdentityModel::Rdf11` or `IdentityModel::Rdf12` for already admitted
snapshots. The provider owns the selected revision's literal/position invariants;
the finder does not coerce revisions. RDF 1.1 rejects nested triple terms.
Source and target can use unrelated native term and graph-name key types.
The identity bridge preserves fixed IRI and literal identity, including lexical
spelling, datatype, abstract language tag and direction.

## Storage contract

Reuse `DatasetSnapshot`, its complete named catalog, and `TripleSource` graph
views. Empty named graphs must have a catalog entry and an empty graph view.
A missing named graph is distinct from an empty graph; the default is always
one logical graph. `graph_isomorphic` compares only the selected graph contents,
while `dataset_isomorphic` includes all graph names and their existence.

Implement `IdentityBridge` for exact graph-name projections and fixed atomic
comparison. The comparison receives the remaining global identity-byte budget,
streams the complete requested native identity records through EOF, and reports
all identity bytes consumed, including representation-specific framing. It must
refuse before exceeding the remaining allowance. Mismatching prefixes cannot
hide a later payload read failure. Exact comparison is required; hash equality
alone is not proof. The provider's selected language-tag identity is independent
of the original source spelling and of its representation-specific byte cost.

`IsomorphismScratch` owns indexed source/target blank ordinals, forward/inverse
bindings and next-candidate frames. Those relations must spill to caller storage;
the controller holds no graph-sized blank collection or backtracking stack.
Keys must have bounded clones. Scratch begins a fresh exclusive attempt, updates
both binding directions atomically, and finalizes even after an operation error.
A failed operation poisons the attempt. Finalization errors suppress the Boolean
and retain any original failure in `IsomorphismError::Cleanup`. A dropped future
requires caller transaction abort; no asynchronous destructor is assumed.

## Complete search and limits

Preflight consumes both inputs completely and indexes distinct appearing blanks,
including dataset graph names and recursively nested components. It excludes
literal metadata from occurrences. A blank-count mismatch proves inequality.
For equal counts, an iterative depth-first loop enumerates every bijection using
indexed candidate frames. One global mapping covers default/named graphs, blank
graph names and nested terms. The verifier checks catalog existence and graph
membership in both directions, consuming opened cursors through successful EOF.
Duplicates and ordering do not change these set-membership conditions.

The reference procedure can require factorial permutations and repeated full
graph scans. This is a completeness contract, not a polynomial-time or scalable
throughput claim. Set explicit global operation/identity-byte/depth budgets;
resource exhaustion is a typed error rather than a negative answer. Operation
steps include opens, every cursor read including EOF, term and bridge access,
scratch operations, candidate transitions and a finalization step reserved before
begin. Cancellation is checked before/after reads and before returning a verdict.
The nested-term stack is bounded by configured depth, independently of graph size.

The architectural requirements and finite completeness argument are described in
[ADR 0003](adr/0003-rdf-isomorphism-search.md). Unit fixtures test full bijection
search, injectivity, empty graphs, nested/global identities, set semantics and
late failures. Finite fixtures alone do not establish a production adapter's
snapshot admission, spillable state or bounded cache behavior.
