---
title: Selected numeric values
permalink: /architecture/selected-numeric-values/
nav_order: 20
grapharch:
  subject: urn:inference-engine:docs:selected-numeric-values
---
# ADR 0006: Selected numeric values

Status: Accepted

## Decision

Numeric reasoning must conform to the selected datatype map in
[RDF 1.2 Semantics](https://www.w3.org/TR/2026/CRD-rdf12-semantics-20260924/#D_interpretations).
A datatype map supplies prescribed lexical-to-value mappings and value spaces.
The mandatory string, language-string and directional-language-string map is
independent of explicitly selected integer and decimal operations. Encountering
a datatype IRI does not select it. Unsupported requested operations fail before
execution.

`rdf-reasoning` owns semantic clause definitions. `xsd-datatypes` owns strict
numeric lexical mappings and exact value identity. The engine implements native
value reads and comparisons for those declared operations. It does not replace
numeric parsing with floating-point conversion or apply XML whitespace-facet
processing to an RDF literal's lexical form.

The [shared execution kernel](0001-datalog-kernel-storage-and-graph-scope.md)
uses explicit value comparison in a stronger-regime proof search. Exact simple
entailment and checked negative fragments use exact RDF term identities. Numeric
value identity preserves integer/decimal aliases and signed decimal zero without
rewriting assertions, term IDs, datatype IRIs or provenance. The same target blank
has one assignment throughout a proof; comparisons of its candidate values use
the selected semantics, including inside triple terms. Quoted contents supply
term structure and never become asserted triples.

## Storage and work

A value-aware matcher does not send a bound term ID to an identity-only index
when a distinct RDF term can denote the same selected value. It uses authoritative
source scans. An optimized value index must implement the same complete candidate
selection contract and preserve original term IDs. Graph scope and immutable term
identity come from caller-owned source and target views.

A numeric lexical reader opens one exact term on demand. Native operations retain
bounded term-pair worklists, at most two interpreted values, one configured lexical
buffer and a fixed read buffer. The lexical buffer cannot exceed the shared
interpreter's hard limit. The same buffer and value bounds apply independently of
graph cardinality. Source tuples, graph dictionaries and value-equivalence indexes
are not collected in memory.

All repeated operand reads count toward one lexical-byte budget for the proof
search. Native metadata, structure, payload and interpretation operations consume
the same work budget as matching and backtracking. Limits are checked before
another operation. The interpreter consumes a complete bounded UTF-8 lexical
form; the engine does not invent a second streaming numeric parser.

## Results and failures

A native value is available only after successful payload EOF, metadata and UTF-8
validation, strict shared interpretation and cancellation checks. Storage errors,
reader contract violations, cancellation and exhausted limits abort the attempt.
A semantic result cannot conceal a late failure in an inspected operand.

The proof search proves a target through consistent matching and declared value
operations. Failure to find such a proof is inconclusive. It does not establish
source consistency, non-entailment or completeness of a datatype map. Source
consistency and inferred-fact publication require their own completed procedures.
Reports retain work observations; callers retain graph/snapshot identity and
implementation identity. Deserialized reports do not independently validate proofs.
