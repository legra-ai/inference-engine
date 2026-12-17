---
title: Selected numeric value proofs
permalink: /numeric-datatypes/
nav_order: 21
grapharch:
  subject: urn:inference-engine:docs:numeric-datatypes
---
# Selected numeric value proofs

`NumericProofSearch` can prove a graph target using explicitly recognized
`xsd:integer`, `xsd:decimal`, `xsd:float` and `xsd:double` values. For example,
it can match the object `"+001"^^xsd:integer` to `"1.00"^^xsd:decimal` when both
datatypes are selected, or `"1E400"^^xsd:float` to `"INF"^^xsd:float`.
It reuses `xsd-datatypes` for strict parsing and exact values, and the graph
matcher for one consistent target blank-node assignment.

RDF term IDs and asserted triples keep their original identities. A datatype
that is not selected has no numeric value operation, even when its lexical form
looks numeric. Unsupported requested operations fail when constructing the search.
The mandatory RDF 1.2 datatype map is independent of this selection.

## Floating values

`xsd:float` and `xsd:double` use the XML Schema 1.1 value spaces as implemented by
`xsd-datatypes`. A lexical form is rounded directly to binary32 or binary64 with
round-half-to-even, so `"16777206.5"` and `"16777205.5"` denote the same float
while `"16777207.5"` does not. Out-of-range forms such as `"1E400"` denote the
signed infinity. Values compare by datatype value identity, not IEEE `==`:

- positive and negative zero are distinct values;
- each floating space has exactly one NaN, equal to itself as a value identity;
- float, double and decimal value spaces are disjoint, so `"1"^^xsd:float`,
  `"1"^^xsd:double` and `"1"^^xsd:decimal` denote three different values.

## Negative decisions

`Rdfs12FragmentEntailment::check_numeric` extends the restricted literal-free
fragment with selected numeric literals in root object positions. Every admitted
selected literal is read through EOF and strictly interpreted; in the countermodel
it denotes exactly its prescribed value. Ordinary-projection matching then uses
the same exact value comparison. `NotEntailed` with `OrdinaryProjection` is a
checked RDFS countermodel, and therefore also an RDF countermodel for the same
datatype map. It decides, for example, that `"0"^^xsd:float` does not entail
`"-0"^^xsd:float`.

Opaque, mandatory-map and unselected literals, and literals inside triple terms,
remain `Unsupported` with the `Literal` restriction. A selected literal whose
lexical form has no value yields `IllTypedLiteral`; in the source this means no
interpretation satisfies the graph, so it is never used as a countermodel.
Admission and matching share one cumulative lexical-byte budget.

## Rust API

Construct `NumericProofSearch` with a finite selection of
`xsd_datatypes::XsdNumericDatatype`, `EntailmentLimits` and
`NumericValueLimits`. `NumericDatatypeSelection::try_new` validates the same
selection for `check_numeric`; any datatype other than integer, decimal, float,
double and int is refused before execution. Its asynchronous `check` takes immutable `TripleSource`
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

## Int and XMLLiteral values

`xsd:int` is derived from `xsd:integer`: its valid forms denote integer values,
so `"+003"^^xsd:int` proves `"3"^^xsd:integer` and `"3.00"^^xsd:decimal` when
those types are selected. `" 3 "^^xsd:int` and `"2147483648"^^xsd:int` are
ill-typed. Int/float and int/double are disjoint; int/integer and int/decimal are not.

Add `rdf:XMLLiteral` with `NumericProofSearch::with_xml_literal`,
`NumericDatatypeSelection::with_xml_literal` or
`LiteralRuleSelection::with_xml_literal`. `"<a b='1' c='2'/>"` and
`"<a c='2' b='1'></a>"` are the same XMLLiteral value; `"<"` is ill-typed
(`NumericLiteralDiagnostic::XmlLiteralLexical`). XML depth, node and byte refusals
are errors (`NumericValueError::XmlInterpretation`). XMLLiteral values are disjoint
from string and numeric values, reported by
`NumericDatatypeConflictId::XmlLiteralDefault` and `XmlLiteralNumeric`.

## Selected typing and contradictions

`NumericLiteralTyper` executes the shared integer, decimal, float, double, int
and XMLLiteral `GrdfD1` clauses from
validated metadata. It reads all supplied literal occurrences through EOF and
retains original keys, roots, paths and source/target roles in inference evidence.
Encountered or graph-declared datatypes never select an operation implicitly.
A retained lexical diagnostic prevents promotion of the attempt.

`NumericDatatypeConflictChecker` executes the selected shared two-premise
contradiction clauses on a source-only closure. Every selected numeric class is
disjoint from each mandatory string class. Decimal, float and double are distinct
XSD value spaces, so a member of two of them (`NumericDatatypeConflictId::Numeric`)
is a contradiction. Integer and decimal overlap, so their joint membership is not. A diagnostic retains the exact member
and both original premises. Zero diagnostics do not establish consistency.

## Source consistency

`Rdfs12SchemaEntailment::check_numeric_consistency` checks an immutable source
against a separate model theorem. Supply selected `RdfNumericLiteralRuleId` keys
and `NumericValueLimits`. It accepts the existing ordinary-schema grammar plus
selected numeric datatype/Literal declarations, numeric self-subclass edges and
an asserted integer-subclass-decimal edge when both meanings are selected.
Subclass edges between different value spaces, such as float to double, are not
admitted.
It reads root and nested object literals through EOF without constructing a
closure. `Consistent` means this admitted source has a model; `Inconsistent`
retains a fully inspected lexical witness. Other source forms return `Unsupported`.
The fragment's step budget bounds native inspection, separately from byte bounds.

For source graphs outside that model grammar, `Rdfs12NumericSource` composes
selected typing, shared numeric class axioms, the existing source preparation and
numeric/default contradiction checks. For example, a string object on a property
whose range is selected integer, or a selected decimal object on a property whose
range is selected float, yields a disjoint-membership witness. Its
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
profiles remain future work. Selected float and double literal typing, RDFS source
consistency and datatype conflicts use the shared `rdf-reasoning` clauses;
`+0`/`-0` stay distinct values, each floating space has one NaN and `INF`,
`+INF` and `-INF` are valid lexical forms.
