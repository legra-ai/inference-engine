---
title: Complete RDF isomorphism search
permalink: /isomorphism-architecture/
nav_order: 17
grapharch:
  subject: urn:inference-engine:docs:isomorphism-architecture
---
# ADR 0003: Complete RDF isomorphism search

Status: Accepted

## Decision

The engine finds [graph and dataset isomorphism](https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism)
by complete finite blank-node bijection search over caller-owned immutable
`DatasetSnapshot` inputs. This execution follows ADR 0001 and reuses ADR 0002's
catalog and per-graph scans. A supplied certificate or noninjective entailment
match is not the existential isomorphism finder.

Source and target native identities are independent. A three-operation bridge
projects their checked graph-name keys to their respective term domains and
compares fixed atomic RDF identities exactly. The selected RDF 1.1 or RDF 1.2
identity contract is explicit; no revision coercion occurs. Literal identity
includes lexical spelling, datatype, abstract language-tag identity and direction,
not datatype value equality. Bridge comparisons stream the requested identity
through EOF within the remaining byte budget and report exact bytes charged.
Unsupported or incomplete comparisons fail rather than supply partial equality.

Caller-owned indexed scratch stores deduplicated blank ordinals, forward/inverse
bindings and candidate positions per search depth. Bind/unbind are atomic; errors
poison the exclusive attempt. Backtracking is iterative, with no graph-sized
in-memory frame stack or target cardinality cap. The procedure may require
factorial time. An explicit global work budget bounds execution, without a
polynomial-time or throughput claim.

Complete preflight consumes both selected inputs, including nested terms and
empty graph declarations. One mapping covers all dataset graph-name, default,
named and nested blanks. Every complete candidate preserves catalog existence
and triple membership in both directions; duplicates and order do not matter.
Fixed atomics remain fixed, and nested triples map componentwise without becoming
assertions. Exhausting all finite bijections proves false; exhausted work, bytes,
depth, counters, storage or cancellation produces a typed error.

Scratch begin/finalize are explicit. The controller reserves finalization work
before beginning, and finalization failure suppresses any Boolean while retaining
prior failure context. Dropping the operation future requires caller transaction
abort, following the storage transaction contract; async Drop is not assumed.
Open cursors consume successful EOF and final epoch checks before a verdict.
Per-literal traversal stacks are bounded by the configured term-depth limit;
all graph-sized state belongs to indexed/spillable caller storage.

## Completeness argument

Preflight indexes precisely the finite appearing blank sets, including dataset
graph-name blanks and nested components, with exact-key deduplication. Different
cardinalities preclude a bijection. Indexed depth frames enumerate each injective
assignment of n source blanks to n target blanks exactly once, hence every n!
bijection. Fixed atomic identity and componentwise nested identity uniquely extend
that assignment. Two-direction catalog and triple membership are the defining
isomorphism conditions: a successful candidate proves isomorphism; exhaustive
rejection proves non-isomorphism. Incomplete execution supplies neither verdict.
This argument relies on admitted immutable snapshot and scratch/bridge contracts;
finite fixtures are evidence for the controller, not a proof of arbitrary adapters.
