---
title: The check command
permalink: /architecture/check-command/
nav_order: 33
grapharch:
  subject: urn:inference-engine:docs:check-command
---
# ADR 0019: The check command

Status: Accepted. Leaving out rules that no finding depends on is not implemented.

## Context

A normal run reports the contradictions it finds, but its purpose is the facts.
Someone who only wants to know whether data is consistent has to throw the facts
away, and a build that must stop on bad data has to use `--strict`, which gives no
report. Many contradictions show only after inference, so a separate checker would
need the same rules and could disagree with the command.

## Decision

`inference-engine check [OPTIONS] [INPUTS]...` is a normal run that writes no
facts. It reads the same inputs, runs the same rules with the same defaults, and
finds the same problems. Nothing else in the design has a second version.

| | Normal run | `check` |
| --- | --- | --- |
| Asserted and inferred facts | written | not written |
| Validation report, provenance, distribution ([ADR 0013](0013-run-metadata.md)) | written | the same |
| Summary on stderr | written | the same |
| Exit status with a violation | 0, or 1 with `--strict` | 1 |

The output is N-Quads on stdout, with the report in a named graph. `--output`,
`--output-format`, `--metadata-output`, `--no-provenance`, `--no-distribution` and
`--distribution` work as in a normal run. The inputs link to the report with
`dqv:hasQualityMetadata` as in a normal run; only the link from the output dataset,
which `check` does not have, is missing.

A file with the name `check` is given as `./check`. Only the first argument selects
the command.

### Exit status

| Status | Meaning |
| --- | --- |
| 0 | The run is complete and has no result with severity `sh:Violation`. |
| 1 | The run is complete and has at least one violation. With `--conformance-disallows`: a result with one of these severities. |
| 2 | The question has no answer: wrong usage, or an input, limit or output error. |

A build can therefore tell bad data from a check that did not run. A normal run
keeps its statuses.

A warning does not change the status. `sh:conforms` is stricter, as in SHACL: it is
`false` with any result of `sh:Info` or worse ([ADR 0028](0028-shacl-reports.md)). An unchecked literal is a warning, so `check` can exit with
0 while one literal was not checked. The summary says so.

### Options that are refused

These are usage errors, not ignored:

- `--no-quality` and `--no-metadata`: nothing would be left.
- `--emit`, `--same-as` and `--include-axioms`: they select or shape facts.
- `--strict`: it stops without a report, and `check` already fails on a violation.
- a `--rules` selection that checks nothing, such as `rdfs-core`, without
  [shapes](0025-shacl-validation.md): the result would always be "no problems".

### The summary names problems

The summary of both commands lists the first 10 results after the counts, in the
order of the report, violations before warnings. The rest is a number that points
to the report. Each line has the kind of problem, the focus node, the path and the
value.

stderr often ends up in the log of a build, which more people can read than the
data. So each term is tested before it is printed, with the patterns of
[ADR 0013](0013-run-metadata.md) for an account name in a path, the host name, an
e-mail address and a credential in a URL:

- A value that matches is replaced by the kind of personal data, as in
  `(withheld: e-mail address)`.
- The same holds for a focus node, since `mailto:` IRIs are common subjects. The
  line then still has the kind of problem and the path.
- A term is printed in N-Triples form, with control characters escaped, and is cut
  after 200 characters.

The patterns are exact and few. A name or an account number is not recognized, so
the summary can still show personal data. `--quiet` leaves out the list and keeps
the counts. The validation report is part of the output that the user asked for. It
has the values, as today.

### What a check can leave out

`check` may skip work that cannot change a finding:

1. **Writing facts.** No fact is resolved to text or written.
2. **Names for equal terms.** The closure already keeps one representative for each
   set of equal terms ([ADR 0017](0017-owl2-rl-beyond-the-relational-core.md)).
   `check` never expands a set. It does report every contradiction in one.
3. **Rules that no finding depends on.** Later, and only as described below.

The first version does 1 and 2. For 3, the compiler would follow the rules backwards
from the checks and drop those that no check can reach. Datatype and equality checks
read derived tuples too, so they count as checks. This changes the evaluation, and
is a decision of its own once its gain is measured.

### Equal findings

For the same inputs, rules and limits, `check` and a normal run have the same
results. A result is its graph, kind, focus node, path, value, severity and message.
IRIs that depend on the run, and the times, differ.

`--max-memory` is one of those limits: a contradiction among more equal terms than
fit in memory is reported as a kind of its own. Both commands therefore have to make
that decision with the same memory. Memory that `check` saves on output must not
change it.

### SHACL shapes

Validation against the shapes of a user will be part of `check` later. This version
has no option or interface for it.

## Tests

`tests/cli_check.rs`:

- For every fixture of the command tests, and for generated graphs, the results of
  `check` equal those of a normal run: with the default rules, with `rdfs` alone and
  with `owl-equality` alone.
- The same with a `--max-memory` that is too small for a contradictory set of equal
  terms, and with one that is just large enough.
- The output has no asserted or inferred fact, also with named graphs.
- Thousands of equal terms add no output, and a contradiction among them is
  reported.
- Status 0 without problems and with only a warning, 1 with a violation, and 2 for
  a parse error, a missing file, a reached limit and a closed output.
- Every refused option gives status 2 and names the option.
- An input with the name `check` is read as `./check`.

`tests/cli_summary.rs`:

- 10 results are listed, and an eleventh is counted.
- A value and a focus node with each of the four kinds of personal data are
  withheld, and the text is nowhere in stderr.
- A literal with terminal control characters is escaped.
- The exit statuses of a normal run are unchanged, with and without `--strict`.

## Consequences

- `check` costs about as much inference as a normal run. In a measurement with
  1 million triples, not writing the inferred facts took 22% off the CPU time;
  leaving out the asserted ones too saves more.
- Exit status 1 of `check` always means a problem in the data. A normal run still
  uses 1 for every failure.
- The summary of a normal run gets longer. Programs should read the report.
