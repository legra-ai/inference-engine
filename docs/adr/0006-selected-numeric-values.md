---
title: Selected numeric values
permalink: /architecture/selected-numeric-values/
nav_order: 20
grapharch:
  subject: urn:inference-engine:docs:selected-numeric-values
---
# ADR 0006: Selected numeric values

Status: Accepted. The selection catalogue is superseded by
[ADR 0008](0008-selected-datatype-catalogue.md).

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

## Floating values and checked refutation

Selected `xsd:float` and `xsd:double` use the shared lexical mapping, which rounds
each form directly to the target width with round-half-to-even and maps overflow
to the signed infinity. Comparison is value identity: signed zeros are distinct,
each floating space has one NaN identity, and the float, double and decimal spaces
are disjoint. IEEE arithmetic equality is never used.

A negative decision with selected values extends the restricted literal-free
fragment only by selected literals in root object positions. Each such literal
denotes its prescribed value in the fragment's free standard completion; this adds
value-space individuals but no ordinary predicate facts, so failed value-aware
matching of the ordinary projection is a countermodel. Opaque, mandatory-map and
unselected literals, and literals inside triple terms, remain outside the fragment.
A refused selected lexical form leaves the fragment and is never a countermodel.

The shared clause catalog defines literal typing, numeric classes and conflicts
for integer, decimal, float, double and int; a separate shared catalog defines
them for XMLLiteral. Floating typing, source consistency and conflict checks use
those clauses; the shared disjointness pairs report a member
of two distinct value spaces among decimal, float and double.

## Int and XMLLiteral values

Selected `xsd:int` uses the shared `xsd-datatypes` mapping. It is derived from
`xsd:integer`, so each valid form denotes an integer value: `"3"^^xsd:int`,
`"3"^^xsd:integer` and `"3.0"^^xsd:decimal` are one value, and int, integer and
decimal never conflict. Forms outside -2147483648 through 2147483647, and forms
with leading or trailing whitespace, are ill-typed; no XML whitespace facet is
applied to RDF lexical forms. The decimal-space disjointness from float and double
covers int through the shared int/float and int/double clauses.

Selected `rdf:XMLLiteral` uses the shared `rdf-reasoning` XMLLiteral interpretation.
Values are normalized DOM fragments compared by DOM identity, so equal fragments
with different attribute order or quoting are one value. Only invalid XML content
is ill-typed; byte, depth and node refusals are execution errors, never evidence.
The XMLLiteral space is disjoint from the mandatory string spaces and every
numeric space; the shared XMLLiteral conflict clauses report a member of both.
One interpreted XMLLiteral value is bounded by the shared byte, depth and node
limits, and at most two values are retained during comparison.

`LiteralRuleSelection` carries the explicit numeric and XMLLiteral selection
through typing, source preparation, conflicts and model admission;
`NumericProofSearch` selects XMLLiteral for value
comparison and checked refutation. Encountering either datatype never selects it.

## Numeric source consistency

Affirmative source consistency requires an explicit extension of the
ordinary-schema model from [ADR 0005](0005-default-map-source-consistency.md).
Selected integer, decimal, float, double and int class extensions are their prescribed
value spaces; the integer space is contained in the decimal space, and the
decimal, float and double spaces are pairwise disjoint. The datatype class
contains the selected datatype denotations as well as the mandatory three.
Literal values include these spaces and fresh atoms for opaque literals, chosen
outside every fixed recognized space. Valid recognized lexical forms receive
prescribed values; an invalid recognized lexical form has no interpretation.
Ordinary class extensions remain universal and ordinary predicate extensions
contain the admitted source data and their allowed subproperty consequences.
The free triple-term interpretation extends to these values without asserting
quoted contents. All other standard vocabulary conditions retain the established
completion.

Source admission adds only selected datatype declarations, selected self-subclass
edges, selected subclass-of-Literal edges, and asserted integer-subclass-decimal,
int-subclass-integer and int-subclass-decimal edges when both meanings are
selected. A selected XMLLiteral class extension is the DOM-fragment value space,
disjoint from every other fixed space; only its declarations, self-subclass and
subclass-of-Literal edges are admitted. Cross-space subclass edges are not admitted. These asserted edges are actual generators
of the subclass relation. Their extension inclusions justify their consistency;
inclusion alone never asserts a subclass edge. Transitive paths through Literal
and Resource preserve the required inclusions. The reverse decimal-subclass-integer
edge, numeric range restrictions and other fixed-class constraints are outside
this theorem. Entailment and negative-decision admissions are not broadened.

Complete recursive source admission and all inspected payloads must reach EOF
before returning a consistency verdict. The shared lexical inspection operation
is reused by model admission and numeric typing. Native interpretation-capacity
failures are execution errors, never evidence of an ill-typed literal. The model
procedure retains one diagnostic and one capped lexical buffer, with cumulative
work and byte limits, and neither materializes a graph nor runs a closure.

Source-only preparation is a separate composition: validate original literals,
execute selected shared metadata clauses, seed shared numeric class declarations,
complete the existing source rules, and execute shared numeric/default
contradiction clauses. Numeric spaces overlap one another but are disjoint from
the mandatory string spaces. Target context cannot participate in this source
check. A completed contradiction scan with zero diagnostics is inconclusive
outside the model-admission theorem. Every intermediate write remains unpublished
caller-owned scratch; any failure invalidates the attempt.

## Selected-map schema decisions

`Rdfs12SchemaEntailment::run_selected` decides literal-free RDFS requests under
a selected map with the [schema model](../rdfs-schema.md). The source may use
the selected-datatype declarations admitted for numeric consistency. It may
also type a term by a fixed datatype class, or declare such a class as the
`rdfs:domain` or `rdfs:range` of an ordinary property. Each resource the closure
types by datatypes denotes a literal value, using the value regions of
[ADR 0007](0007-rdf-entailment-regime.md): it is typed by every datatype
containing its typing's values, and the closure is completed again. The graphs
are literal-free, so no value is named. Typings sharing no value, or a typed
datatype IRI, make the source `Inconsistent`. A resource typed only by
`rdfs:Literal` denotes itself, since literal values need not belong to a mapped
datatype.

A resource takes a value of its own when enough values with exactly its entailed
datatypes exist. Otherwise its value is chosen by cases: three objects of an
`xsd:boolean` range share two values, and an `xsd:integer` is negative or not
when both halves are selected. The alternatives were to refuse these sources, or
to reuse the RDF regime's matching of every assignment against one closure. The
second is wrong under RDFS, because an equated property or class changes which
rules apply. Each case is therefore closed separately, in scratch that the caller
supplies through `ValueCaseStore`; the source closure is shared and never copied.
`DatatypeRestrictedExtension` remains only for a case that would equate a triple
term or an RDF, RDFS or XSD name, or that equates a component of a triple term
typed by a datatype. The [schema model](../rdfs-schema.md#value-cases)
gives the procedure and its soundness and completeness argument.

Target typings into datatype classes and `rdfs:Literal` are decided in the same
models, where such a class holds exactly the terms the closure types by it.

Subproperty is intensional. A missing closure path between distinct ordinary
named properties is false in the model, even when the extensions are included
in each other. With `xsd:integer` and `xsd:string` selected, disjoint ranges
make `:p` empty, but `:p rdfs:subPropertyOf :q` is still not entailed. This
decides `horst-01-subPropertyOf-intensional`, and the inherited matrix is
48 of 48.
