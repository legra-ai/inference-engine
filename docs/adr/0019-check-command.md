---
title: The check command
permalink: /architecture/check-command/
nav_order: 33
grapharch:
  subject: urn:inference-engine:docs:check-command
---
# ADR 0019: The check command

## Context

A normal run reports the contradictions it finds, but its purpose is the facts. Someone who only wants to know whether
data is consistent would have to throw the facts away. A build that has to stop on bad data would have to use
`--strict`, which gives no report. Many contradictions show only after inference, so a separate checker would need the
same rules and could disagree with the command.

## Decision

- **`inference-engine check` is a normal run that writes no facts.** It reads the same inputs, runs the same rules with
  the same defaults, and finds the same problems. Nothing has a second version for it.
- **For the same inputs, rules and limits, both runs have the same results.** A result is its graph, kind, focus node,
  path, value, severity and message. The memory limit is one of those limits: memory that `check` saves must not change
  what it finds.
- **The validation report is the output and cannot be switched off.** The other metadata is the same as in a normal run
  ([ADR 0013](0013-run-metadata.md)).
- **The exit status tells bad data from a check that did not run:**

| Status | Meaning |
| --- | --- |
| 0 | The run is complete and has no result with severity `sh:Violation`. |
| 1 | The run is complete and has at least one violation. With `--conformance-disallows`: a result with one of these severities. |
| 2 | The question has no answer: wrong usage, or an input, limit or output error. |

- **The statuses of a normal run are its own**: findings leave it at 0, and with `--strict` a violation gives 1.
- **A warning does not change the status.** `sh:conforms` is stricter, as in SHACL
  ([ADR 0028](0028-shacl-reports.md)). If it is `false` and the check passes, the command says so.
- **Options without a meaning for a check are usage errors, and are never ignored**: those that select or shape facts, those
  that leave out the report, and `--strict`, as `check` already fails on a violation. So is a selection of rules
  that checks nothing, without [shapes](0025-shacl-validation.md): the answer would always be "no problems".
- **`check` leaves out only work that cannot change a finding**: to write facts, and to give a fact to each name of an
  equal term. It applies every selected rule. To drop the rules that no finding depends on changes the evaluation, and
  is a decision of its own that needs a measured gain.
- **The summary of both commands lists the first problems on stderr**, violations before warnings, and points to the
  report for the rest. `--quiet` leaves out the list and keeps the counts.
- **The summary withholds personal data.** stderr often ends up in the log of a build, which more people can read than the
  data. A term that has an account name in a path, the host name, an e-mail address or a credential in a URL is
  replaced by the kind of what it has. Nothing that is printed can control a terminal. The report has the values, as the
  user asked for it.
- **Only the first argument selects the command.** A file with the name `check` is given as `./check`.

## Alternatives

- **A separate checker**, with rules of its own. It could disagree with the command.
- **`--strict` for builds.** It stops at the first problem and gives no report.
- **One exit status for bad data and for a check that failed.** A build could not tell them apart.

## Consequences

- `check` costs about as much inference as a normal run, and saves the time to write the facts.
- `check` can pass while a literal was not checked. The summary says so.
- The patterns for personal data are exact and few, so the summary can still show other personal data, such as a name.
- Programs should read the report, not the summary.

[Design](../design/findings.md) explains the summary, and what holds for both commands.
