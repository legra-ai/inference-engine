---
title: What a SHACL report says
permalink: /architecture/shacl-reports/
nav_order: 42
grapharch:
  subject: urn:inference-engine:docs:shacl-reports-design
---
# ADR 0028: SHACL reports

## Context

A SHACL validation report has a verdict, `sh:conforms`, and results. Conformance suites compare whole reports, so each result counts.

The engine has more to say than SHACL: which statements no rule uses, which files it did not load, which terms have no effect. No shape
asks for these remarks, and as results they would make good data fail. Shapes can also have terms that no version of SHACL knows, or refer to
shapes that are not there. That can be a mistake, or part of an ontology that declares more than a check needs.

## Decision

### Severities and the exit status

- **`sh:conforms` is false if there is a result with a severity that counts.** By default these are `sh:Violation`, `sh:Warning`
  and `sh:Info`, as in SHACL 1.2. Others, such as `sh:Debug` or one of the user's own, do not count.
- **`--conformance-disallows` gives another set**, and `any` stands for every severity, as in SHACL 1.0. The report states the set only
  if it is not the default.
- **There is one set for a run.** It also decides whether a node conforms to a nested shape, to `sh:condition` and to the condition of a
  rule. So a rule runs for a node exactly if a validation with that set says that the node conforms.
- **`check` ends with status 1 if there is a violation.** With `--conformance-disallows` it does if `sh:conforms` is false. If it passes although
  `sh:conforms` is false, it says so on stderr. A normal run and `--strict` do not look at `sh:conforms`.

### Notes

- **What the engine says about its own check is a note, and no result.** A note is an `ekg-data-quality:Note`. It is no `sh:ValidationResult`,
  `sh:result` does not lead to it, and it has no severity. It never changes `sh:conforms` or an exit status.
- **Notes are in the report by default**, as nobody switches on what they do not know about. Only `--no-quality` leaves them out,
  with the report.
- **Personal data in the metadata of a run is a note**, as it is about the run and not about the data.
- **What the rules find stays a result.** Contradictions and invalid literals are mistakes in the data. A run without rules that find
  problems has exactly the report of SHACL.
- **The rules and shapes of a run do not see its report** ([ADR 0024](0024-the-engine-as-a-library.md)).

### Results

- **Each result is there as often as SHACL counts it, up to 1,000 times.** After that a note has the number. As a finding of the library and
  as a line on stderr it is there once.
- **`sh:sourceConstraint` names the query or expression** that found the result, or the shape that an expression gave.

### Terms and shapes that the engine cannot use

- **A term that no version of SHACL has is refused on every shape.** It is likely to be misspelled.
- **A term that the engine does not support is refused if its shape takes part**: if the shape has a target, or something that takes part
  refers to it. Otherwise it has a note. So an ontology can declare functions, types of targets and shapes that nothing uses.
- **A reference to a shape that nobody describes has a note, and never a check in part without an error.** As a value of `sh:property` it ends the run
  once a node has to be checked with it. Any other reference is to a shape that every node conforms to, as SHACL says.
- **A rule with a condition that nobody describes is refused**, and with it all SHACL rules. It would infer facts about all its nodes.
  The [profile](0029-one-profile-switch.md) `unguarded` follows the letter of SHACL instead.

## Alternatives

- **Notes as results with `sh:Debug`.** The default set does not count it. But they would still be results that no shape has,
  tests that compare reports would fail, and `any` would count them.
- **Notes in a graph of their own.** People would have to know about it. A reader of SHACL skips a node that is not a
  result, so nothing is won.
- **`check` ends with 1 whenever `sh:conforms` is false.** Builds that accept warnings would fail.
- **An option for a report without repeated results.** Who wants each once can ask for distinct ones.
- **Refuse all shapes if one reference leads nowhere.** Published vocabularies such as DASH have such references.

## Consequences

- `sh:conforms` is false for data that has only results with `sh:Info`, while `check` passes.
- A result with `sh:Info` keeps a node from a rule with that condition.
- A result that SHACL counts more than 1,000 times makes the report differ from that of SHACL.

[Design](../design/shacl-validation.md#repeated-results) explains the details, with all kinds of references and terms.
