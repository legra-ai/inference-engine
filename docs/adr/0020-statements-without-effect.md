---
title: Statements without effect
permalink: /architecture/statements-without-effect/
nav_order: 34
grapharch:
  subject: urn:inference-engine:docs:statements-without-effect
---
# ADR 0020: Statements without effect

Status: Accepted. Implemented. [ADR 0028](0028-shacl-reports.md) changed the form in the report: these
are notes, and no longer results.

## Context

The rules read only part of OWL. A statement such as
`ex:Parent rdfs:subClassOf [ owl:someValuesFrom ex:Person ; owl:onProperty ex:hasChild ]`,
or one with `owl:hasSelf`, has no consequence, and `check` then reports "no data
quality findings". A reader can take that as proof that everything was checked. The
run has to say what it did not use.

## Decision

A run reports, in its validation report, the OWL statements that **the selected
rules do not use**. Each such note has the kind
`ekg-data-quality:StatementWithoutEffect` of the
[Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md).
A note never changes `sh:conforms` or the exit status, of `check` or of a normal run, with or
without `--strict`.

### What is reported

A statement is reported for one of these causes, each in its own message:

1. **No selected rule reads its term.** The predicate, or the class of an
   `rdf:type` statement, is in the OWL namespace and none of the selected rules, the
   equality of representatives (`owl:sameAs`, functional and inverse functional
   properties) or the list handling reads it. Examples: `owl:hasSelf`,
   `owl:minCardinality`, `owl:ReflexiveProperty`, `owl:disjointUnionOf`. The set
   is derived from the rules that the run applies, not kept by hand, so a rule
   that is added is no longer reported. A term that a rule file of the run names is
   read too.
2. **Another rule set would read it.** The same as 1, but a rule block that the run
   did not select reads the term, for example `owl:TransitiveProperty` with
   `--rules rdfs`, or `owl:propertyChainAxiom` and `owl:unionOf`, which the block
   `owl-lists` reads and the default does not select. The message names that block.
3. **Its value is one that no rule reads.** `owl:maxCardinality` and
   `owl:maxQualifiedCardinality` with a value other than 0 or 1.
4. **`owl:imports`.** Imported documents are not loaded, so the message says that
   their statements were not read. Give them as inputs.

A list that is malformed is a finding of its own and is not reported again.

Terms that carry no logic are never reported: ontology headers, `owl:versionInfo`,
`owl:versionIRI`, `owl:priorVersion`, `owl:deprecated`, declarations such as
`owl:Class` and `owl:NamedIndividual`, and annotations.

A run whose rules find no problems in data, such as `--rules rdfs-core`, has no
validation report and does not count these statements either.

### What is not reported

A statement whose term a rule reads, but which has no effect where it stands:
`owl:someValuesFrom` in a superclass, which OWL 2 RL reads only in a subclass, or a
list that is broken. Telling these apart needs the grammar of the profile, which the
optional OWL profile check will bring, through `owl-profile-validator`. The messages
and the documentation say "not used by the selected rules", never "outside OWL 2 RL",
and never that a report without such notes means that every statement had effect.

### Counts, not one note per statement

One large ontology can have 100,000 such statements. The report has one note per
graph, cause and term: the focus node is the subject of the first such statement, the
value is the term, and the message counts the distinct statements. The summary on stderr counts
them as well, after the warnings, and is left out by `--quiet`.

The counts are kept outside memory like the other findings, by (graph, cause, term).
A run whose input has no OWL term that it does not use does no work for this.

## Tests

- Every OWL term of the namespace is either read by some rule block, listed as
  without logic, or reported; a test fails when a term is in none of these.
- Each cause gives its note, with the count, in the default graph and a named one.
- `--rules rdfs` names the block that would read `owl:TransitiveProperty`.
- 100,000 statements with `owl:hasSelf` give one note, in bounded memory.
- Exit statuses are unchanged, with `check` and with `--strict`.
- `check` and a normal run have the same such notes.

## Consequences

- At first these were results with `sh:Info`, so the report had to say that `sh:Info` does not
  count for `sh:conforms`, which is not what SHACL says. [ADR 0028](0028-shacl-reports.md) ended that.
- The ontology has one new kind, `StatementWithoutEffect`. Like `UncheckedLiteral` it is
  a limit of the check and not a flaw of the data, so it has no quality dimension.
