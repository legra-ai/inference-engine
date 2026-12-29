---
title: Literal values
description: How literals are read, compared and checked, and why a consistency verdict or a refutation with literal values is right.
permalink: /design/numeric-values/
parent: Design
nav_order: 3
grapharch:
  subject: urn:inference-engine:docs:numeric-values-design
---
# Literal values

Three decisions are about the values of literals:

- [ADR 0008](../adr/0008-selected-datatype-catalogue.md): which datatypes can be selected, and what a selection does
- [ADR 0006](../adr/0006-selected-numeric-values.md): how values are compared, and what follows from a comparison
- [ADR 0005](../adr/0005-default-map-source-consistency.md): when a source is consistent

[Values of datatypes](../numeric-datatypes.md) says how to use this part of the library, and lists which values are the same.

## The catalog

`LiteralRuleSelection` is a set of fixed size over `rdf_reasoning::RdfSelectedDatatype::ALL`. These are 41 datatypes: 38 of
XSD 1.1, `rdf:XMLLiteral`, `rdf:JSON` and [`rdf:PlainLiteral`](../adr/0022-the-name-owl2-rl.md). `xsd:string` is mandatory
and is not among them. Constructing a selection cannot fail.

The catalog has the exact value identity of each datatype (`RdfSelectedValue`), the relations between value spaces, and one
conflict identifier for each disjoint pair. `RdfSelectedDatatypeConflictId::selected` gives the conflict clauses for a
selection. A lexical error is a `NumericLiteralDiagnostic::SelectedLexical` with the shared `RdfSelectedValueError`.

Names in the API that start with `Numeric` cover every datatype that can be selected.

Tests prove equal values and refute different ones for each family of datatypes, in memory and through a persisted database
that is closed and opened again.

## Reading and comparing

### Matching by value

A value-aware matcher does not send a bound term ID to an index by identity when another RDF term can have the same
selected value. It scans the source instead. An index by value would have to give the same complete set of candidates, and
keep the original term IDs. The views of the caller supply the graph scope and the immutable identity of terms.

When a datatype derived from `xsd:string` is selected, plain `xsd:string` literals are compared by value too. With
`rdf:PlainLiteral` selected, so are literals with a language tag.

### Memory and work

A reader opens one exact term when it is needed. Native operations keep:

- a bounded worklist of term pairs,
- at most two interpreted values,
- one lexical buffer, whose configured size cannot exceed the limit of the shared interpreter, 1 MiB,
- a fixed read buffer.

These bounds do not depend on the size of the graph. Source tuples, dictionaries and value-equivalence indexes are not
collected in memory.

All reads of operands, also repeated ones, count toward one budget of lexical bytes for the proof search. Metadata,
structure, payload and interpretation use the same work budget as matching and backtracking. A limit is checked before the
next operation. The interpreter takes one complete lexical form in UTF-8 of bounded size; there is no second, streaming
parser.

A value exists only after the payload was read to its end, the metadata and the UTF-8 were valid, the shared interpretation
succeeded and no cancellation was found. A failure late in a payload is therefore never hidden by a result.

### Reports

Reports have counts of the work. The caller keeps the identity of the graphs, the snapshots and the implementation. A report
that is read back from its serialized form is not a proof.

### Numbers and XML

The lexical mapping rounds a form of `xsd:float` or `xsd:double` directly to the width of the target, half to even, and maps
overflow to the infinity with the same sign.

`xsd:int` is derived from `xsd:integer`, so each valid form denotes an integer. Forms outside -2147483648 through 2147483647
are ill-typed, and so are forms with leading or trailing whitespace: no XML whitespace facet is applied to the lexical form
of an RDF literal. The clauses that make float and double disjoint from decimal cover int through the int/float and
int/double clauses.

Values of `rdf:XMLLiteral` are normalized DOM fragments, compared by DOM identity. Fragments with another order of attributes
or other quotes are one value. The shared limits for bytes, depth and nodes bound one value.

One shared catalog of clauses defines literal typing, classes and conflicts. A member of two disjoint value spaces is
reported by the conflict clause of that pair.

## Refutation with selected values

`Rdfs12FragmentEntailment::check_numeric` extends the [literal-free fragment](../rdfs-ground.md) only by selected literals in
root object positions. Each such literal denotes its prescribed value in the fragment's free standard completion; this adds
value-space individuals but no ordinary predicate facts, so failed value-aware matching of the ordinary projection is a
countermodel. The [argument for the fragment](../rdfs-ground.md#why-a-no-is-correct) has the rest.

Opaque, mandatory-map and unselected literals, and literals inside triple terms, remain outside the fragment. A refused
selected lexical form leaves the fragment and is never a countermodel.

## Source consistency

### Consistency under the default map

`Rdfs12SchemaEntailment::check_consistency` admits a source completely and inspects its literals as a stream. Its datatype
map contains the mandatory `xsd:string`, `rdf:langString` and `rdf:dirLangString` datatypes.

The [ordinary-schema model](../rdfs-schema.md) admits literals in normative object
positions, including objects inside triple terms. Literal predicates and literal
subjects are generalized positions and are excluded. Root schema admission uses
the same checked ordinary-name boundaries as structural decisions. Literal datatype
metadata does not assert a triple, declare a datatype, or enlarge the selected map.

#### Why the model exists

Prescribed values interpret valid recognized literals. Each distinct opaque
literal can denote a fresh literal-value atom outside the three prescribed value
spaces. Equal opaque literals share an atom. Invalid lexical forms for an
unrecognized datatype impose no recognized-datatype constraint.

These values extend the ordinary-schema model's resource domain and literal-value
set. Ordinary class extensions contain the resource domain. Ordinary property
extensions contain the asserted pairs propagated along admitted subproperty paths,
with literal denotations substituted for object terms. The fixed default datatype
class extensions retain their prescribed value spaces. Free triple-term
construction is defined over the extended domain. Asserted schema pairs are
included in their relations; extension inclusion alone does not assert a pair.
The admitted root grammar excludes schema paths imposing additional restrictions
on fixed datatype classes. This supplies a model of every completely admitted
source whose recognized literals are well-typed.

A recognized ill-typed appearing literal has no prescribed denotation and prevents
an interpretation of its source, including when it appears inside a triple term.
The controller retains the first complete lexical diagnostic as its witness.

Literal value identification can collapse distinct RDF terms. Model existence
therefore supplies no justification for syntactic negative-entailment tests on
literal-bearing graphs. Target matching and countermodel procedures retain their
independent literal-free admission conditions.

#### Execution

One bounded recursive occurrence cursor reads the immutable selected graph. Literal
inspection opens exactly the authoritative appearing key and consumes its payload
through EOF before continuing. No graph, dictionary or whole lexical form is
collected. The controller retains its bounded traversal stack, the validator's
fixed buffer, counters and one diagnostic.

Traversal and metadata limits bound structural work. One aggregate lexical-byte
budget includes recognized and opaque literal appearances, including repetitions.
A zero-byte budget permits empty lexical forms only after successful EOF probes.
Caller adapters enforce their dictionary, metadata, storage and I/O bounds.

Both consistency and inconsistency results require complete admitted source EOF
and final cancellation checks. Later cursor, reader, metadata, UTF-8, cancellation
or budget failures invalidate pending semantic observations. A missing reader for
an admitted literal is an access-contract error. Unsupported source schema gives
no consistency verdict. Source, dictionary and payload snapshots retain the same
meaning throughout; callers retain their graph/snapshot and implementation identity.
Serialized counters and diagnostics are observations, not independently verified
proofs. The controller does not run a rule closure, allocate scratch, or publish RDF.

### Consistency under a selected map

`check_numeric_consistency` uses an explicit extension of the model above.

#### The extended model

Selected datatype class extensions are their prescribed value spaces. The integer space, for example, is contained in the
decimal space, and the decimal, float and double spaces are pairwise disjoint. A selected XMLLiteral class extension is the
DOM-fragment value space, disjoint from every other fixed space. The datatype class contains the selected datatype
denotations as well as the mandatory three.

Literal values include these spaces and fresh atoms for opaque literals, chosen outside every fixed recognized space. Valid
recognized lexical forms receive prescribed values; an invalid recognized lexical form has no interpretation. Ordinary class
extensions remain universal and ordinary predicate extensions contain the admitted source data and their allowed subproperty
consequences. The free triple-term interpretation extends to these values without asserting quoted contents. All other
standard vocabulary conditions retain the established completion.

#### What the source can declare

Source admission adds only:

- declarations of selected datatypes,
- subclass edges from a selected datatype to itself or to `rdfs:Literal`,
- subclass edges between two selected datatypes when the first value space is contained in the second, such as from
  `xsd:int` to `xsd:integer`.

These asserted edges are actual generators of the subclass relation. Their extension inclusions justify their consistency;
inclusion alone never asserts a subclass edge. Transitive paths through Literal and Resource preserve the required
inclusions. An edge that is not an inclusion, such as from decimal to integer, range restrictions to a selected datatype and
other constraints on fixed classes are outside this theorem. What the entailment and refutation procedures admit is not
broadened.

#### Reading

The complete recursive source admission and all inspected payloads must reach their end before there is a verdict. Model
admission and literal typing use the same lexical inspection. If the interpreter exceeds a capacity, that is an execution
error and never evidence of an ill-typed literal. The procedure keeps one diagnostic and one capped lexical buffer, with
cumulative limits for work and bytes. It neither materializes a graph nor runs a closure.

## Source preparation with selected datatypes

`Rdfs12NumericSource` is a separate composition for sources outside the model:

1. Validate the original literals, and execute the selected shared metadata clauses.
2. Seed the shared class declarations of the selected datatypes.
3. Complete the rules of [source preparation](../rdfs-source.md).
4. Execute the shared contradiction clauses for the selected and default datatypes.

Numeric spaces can overlap one another, but are disjoint from the mandatory string spaces. The context of a target cannot
take part in this check of the source. A completed scan without diagnostics is inconclusive outside the model-admission
theorem. Every intermediate write is unpublished scratch of the caller, and any failure invalidates the attempt.

## Schema decisions with selected datatypes

`Rdfs12SchemaEntailment::run_selected` decides literal-free requests with the [schema model](../rdfs-schema.md). The graphs are
literal-free, so no value is named. The value regions are those of
[RDF entailment](rdf-entailment.md#resources-denoting-literal-values): a resource is typed by every datatype that contains the
values its typing allows, and the closure is completed again.

A resource takes a value of its own when enough values with exactly its entailed datatypes exist. Otherwise its value is
chosen by cases: three objects of an `xsd:boolean` range share two values, and an `xsd:integer` is negative or not when both
halves are selected. Each case is closed separately, in scratch that the caller supplies through `ValueCaseStore`. The
closure of the source is shared and never copied. [Value cases](../rdfs-schema.md#value-cases) gives the procedure, and
[All cases of values](../rdfs-schema.md#all-cases-of-values) its soundness and completeness argument.

`DatatypeRestrictedExtension` is the answer only for a case that would equate a triple term or an RDF, RDFS or XSD name, or
that equates a component of a triple term typed by a datatype.

Target typings into datatype classes and `rdfs:Literal` are decided in the same models, where such a class holds exactly the
terms the closure types by it. A missing subproperty path is false in the model, also when the
[extensions are included in each other](../rdfs-schema.md#subproperties).
