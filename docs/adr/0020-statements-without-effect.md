---
title: Statements without effect
permalink: /architecture/statements-without-effect/
nav_order: 34
grapharch:
  subject: urn:inference-engine:docs:statements-without-effect
---
# ADR 0020: Statements without effect

## Context

The rules read only part of OWL. A statement such as
`ex:Parent rdfs:subClassOf [ owl:someValuesFrom ex:Person ; owl:onProperty ex:hasChild ]`, or one with `owl:hasSelf`, has
no consequence. If `check` then only says that there are no findings, a reader can take that as proof that everything was
checked. The run has to say what it did not use.

## Decision

- **The validation report says which OWL statements the selected rules do not use**, by default. A run whose rules and
  shapes check nothing has no report and does not count these statements.
- **They are notes, not results** ([ADR 0028](0028-shacl-reports.md)). A note never changes `sh:conforms` or an exit
  status, of `check` or of a normal run, with or without `--strict`.
- **A statement is reported for one of these causes**, each with its own message:
  1. No rule set reads its term.
  2. A rule set that was not selected reads its term. The message names that set.
  3. Rules read the term, but not with this value, as for a maximum cardinality other than 0 and 1.
  4. It is an `owl:imports`. Imported documents are not loaded, so their statements were not read.
- **What the rules read is derived from the rules that the run applies**, not kept by hand. A rule that is added makes its
  terms used. A term that a rule file of the run names is used too.
- **Terms that carry no logic are never reported**: declarations, ontology headers and annotations. Every term of OWL is
  read by some rule set, listed as without logic, or reported.
- **There is one note for each graph, cause and term, with the number of statements**, and not one for each statement. The
  summary on stderr counts them too, unless `--quiet` is given.
- **The counts are kept outside memory**, as other findings are. An input without such a term costs no extra work.
- **The words are "not used by the selected rules"**, never "outside OWL 2 RL". Neither a message nor the documentation says
  that every statement had an effect if there is no such note.

A statement whose term a rule reads, but not where the statement has it, is not reported. An example is
`owl:someValuesFrom` in a superclass. To tell these apart needs the grammar of the OWL profile, and that is a question
about the input, not about the rules that ran. A malformed list is a finding of its own, and is not reported again.

## Alternatives

- **Results with `sh:Info`.** In SHACL they make `sh:conforms` false, although the data has no mistake.
- **One note for each statement.** One large ontology can have 100,000 of them.
- **A list of unsupported terms that is kept by hand.** It is wrong as soon as a rule is added.
- **To say nothing.** A report without findings then looks like proof.

## Consequences

- A misspelled term of OWL is reported as well.
- A report without such notes does not mean that every statement had an effect.
- The kind, `ekg-data-quality:StatementWithoutEffect`, is a limit of the check and not a flaw of the data. So it has no
  quality dimension in the
  [Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md).

[Design](../design/findings.md#statements-that-the-rules-do-not-use) explains how the statements are found and counted.
