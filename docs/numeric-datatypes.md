---
title: Selected numeric value proofs
permalink: /numeric-datatypes/
nav_order: 21
grapharch:
  subject: urn:inference-engine:docs:numeric-datatypes
---
# Selected numeric value proofs

`NumericProofSearch` can prove a graph target using explicitly recognized
`xsd:integer` and `xsd:decimal` values. For example, it can match the object
`"+001"^^xsd:integer` to `"1.00"^^xsd:decimal` when both datatypes are selected.
It reuses `xsd-datatypes` for strict parsing and exact values, and the graph
matcher for one consistent target blank-node assignment.

RDF term IDs and asserted triples keep their original identities. A datatype
that is not selected has no numeric value operation, even when its lexical form
looks numeric. Unsupported requested operations fail when constructing the search.
The mandatory RDF 1.2 datatype map is independent of this selection.

## Rust API

Construct `NumericProofSearch` with a finite selection of
`xsd_datatypes::XsdNumericDatatype`, `EntailmentLimits` and
`NumericValueLimits`. Its asynchronous `check` takes immutable `TripleSource`
views and the same `LiteralTermAccess` dictionary for both graphs.

`NumericProofOutcome::Proved` records a positive proof search result.
`Unsupported` means this procedure did not prove the target; it never means
non-entailment. Neither result certifies source consistency. A caller checking
RDFS entailment must also prepare the required RDFS context and apply its source
consistency policy. The command-line profiles do not implicitly select numeric
recognition.

## Storage and failures

Choose graph-local or selected-union views explicitly. The matcher retains capped
target patterns and bindings, and requests source tuples through cursors. It does
not collect a source graph or an equality index. Identity-only probes are disabled
for this operation because different RDF term IDs can denote equal numeric values.

One configured numeric lexical buffer is limited to the shared interpreter's
1 MiB ceiling. At most two interpreted values are compared at once. The aggregate
byte budget includes repeated operands during backtracking. Native structure,
metadata, payload and interpretation work counts against the same step budget as
matching. A selected payload must reach successful EOF before its value is used.
Storage, invalid metadata/UTF-8/lexical forms, cancellation and exhausted budgets
are errors. A failure invalidates the attempted proof.

These bounds apply to the execution service. A storage adapter still needs its
own bounded cursor, metadata, cache and snapshot contract. The small fixture
adapters are test evidence and do not qualify arbitrary production databases.
See [the architecture decision](adr/0006-selected-numeric-values.md) and
[the measured conformance matrix](rdfs-inherited.md).

## Selected typing and contradictions

`NumericLiteralTyper` executes the shared integer/decimal `GrdfD1` clauses from
validated metadata. It reads all supplied literal occurrences through EOF and
retains original keys, roots, paths and source/target roles in inference evidence.
Encountered or graph-declared datatypes never select an operation implicitly.
A retained lexical diagnostic prevents promotion of the attempt.

`NumericDatatypeConflictChecker` executes the selected shared two-premise
contradiction clauses on a source-only closure. Integer and decimal classes are
disjoint from each mandatory string class. Integer and decimal overlap, so their
joint membership is not a contradiction. A diagnostic retains the exact member
and both original premises. Zero diagnostics do not establish consistency.

## Source consistency

`Rdfs12SchemaEntailment::check_numeric_consistency` checks an immutable source
against a separate model theorem. Supply selected `RdfNumericLiteralRuleId` keys
and `NumericValueLimits`. It accepts the existing ordinary-schema grammar plus
selected numeric datatype/Literal declarations, numeric self-subclass edges and
an asserted integer-subclass-decimal edge when both meanings are selected.
It reads root and nested object literals through EOF without constructing a
closure. `Consistent` means this admitted source has a model; `Inconsistent`
retains a fully inspected lexical witness. Other source forms return `Unsupported`.
The fragment's step budget bounds native inspection, separately from byte bounds.

For source graphs outside that model grammar, `Rdfs12NumericSource` composes
selected typing, shared numeric class axioms, the existing source preparation and
numeric/default contradiction checks. For example, a string object on a property
whose range is selected integer yields a disjoint-membership witness. Its
`Prepared` outcome means the supported checks completed; it does not establish
consistency. Both operations retain original RDF identities and require immutable
term metadata and payloads for the whole attempt.

The controller starts with exactly the selected assertions in fresh unpublished
scratch. Its configuration bounds each stated phase; storage adapters also enforce
attempt-wide storage and I/O bounds. It retains at most one diagnostic while
checkers exhaust their selected phases. Discard all staged results after any error
or `Conflicting` outcome. Add target context only after source checking.

Integer/decimal value-space overlap never creates an RDF subclass assertion.
Numeric ranges such as a known nonintegral decimal constrained to integer need
additional value-membership checks and remain outside the current consistency
model. Complete numeric non-entailment, other XSD maps and automatic numeric CLI
profiles remain future work.
