---
title: One switch for profiles
permalink: /architecture/profiles/
nav_order: 43
grapharch:
  subject: urn:inference-engine:docs:profiles-design
---
# ADR 0029: One switch for profiles

Status: Proposed. Changes [ADR 0014](0014-command-line-defaults.md), [ADR 0023](0023-running-sparql-rl-rules.md),
[ADR 0025](0025-shacl-validation.md) and [ADR 0026](0026-shacl-inference-rules.md).

## Context

`--rules` takes two kinds of values: names, such as `rdfs`, and files with rules of the user. A file switches the
default rules off, and those who want both have to know which names to add.

SHACL gets a choice as well. This engine does not follow the letter of SHACL 1.2 everywhere, so that a mistake in the
shapes does not lead to wrong facts, or to a check that finds nothing. People who compare tools
want the letter. Others want the results of pySHACL, and not only in pyshacl-turbo: while they move from one to the other, for
example. A switch for each of these questions would be one more thing to learn each time.

## Decision

**`--profile` selects everything that has a name. `--rules` is only for files.**

| Group | Names | Together? | Default |
| --- | --- | --- | --- |
| What to infer | `owl2-rl`, `rdfs`, and the sets they consist of, such as `owl-equality` | They add up | `owl2-rl` |
| | `no-reasoning`: none of these rules | Alone in its group | |
| How to read SHACL | `shacl-w3c`, `pyshacl` | One of them | `shacl-w3c` |
| Likely mistakes in shapes | `guarded`, `unguarded` | One of them | `guarded`, but `unguarded` with `pyshacl` |

- **Without `--profile`, everything that adds something is on**: all reasoning, the shapes and rules among the inputs,
  the guards and the report. A profile is for those who want less, or something else. Only what excludes
  a default is off, such as `pyshacl`.
- **A name replaces the default of its own group, and no other.** `--profile pyshacl` still has the rules of OWL 2 RL.
  The one exception is that `pyshacl` comes without the guards, as they would change its results. `pyshacl,guarded` has them.
- Names are separated by commas, or the option is repeated. The order means nothing.
- Two names that exclude each other are an error, which says that both belong to the same group.
- The metadata of a run and the validation report name the whole selection, with the defaults. Two runs
  that differ can then be explained.
- The library has the same groups with the same defaults, as types and not as text.

```sh
inference-engine data.ttl                              # OWL 2 RL, SHACL 1.2, guarded
inference-engine data.ttl --profile rdfs
inference-engine check data.ttl --profile pyshacl
inference-engine check data.ttl --profile shacl-w3c,unguarded
inference-engine data.ttl --rules my-rules.srl         # with OWL 2 RL
inference-engine data.ttl --rules my-rules.srl --profile no-reasoning
```

### Files with rules

The rules of a file are added to those of the profile. The rule language is known from the file, so
SPARQL RL, N3 and others need no profile. A value of `--rules` is always a file, whatever its name is.

### SHACL to the letter

These are the places where the documentation says that this engine leaves the letter of SHACL 1.2. The first
step of the implementation is a search of the code and of the cases that conformance suites expect to fail, which
completes the list.

| | `guarded` | `unguarded` |
| --- | --- | --- |
| The condition of a rule names a shape that nobody describes | No SHACL rule runs | The rule runs for all target nodes |
| An expression is `[]`, other than for targets | Refused | It gives nothing |
| `$this`, `$value` and parameters in a query | Have their value everywhere | Only in patterns |

Two more do not depend on it:

- **A result that SHACL counts more than 1,000 times** is there 1,000 times, with a note that has the number. With
  `shacl-w3c,unguarded` such a report is an error instead, as it would not be complete. The number can be larger than
  any disk has room for.
- **Contradictions that the rules find** are in the same report. They come from what is inferred, and not from how
  SHACL is read, so `--profile no-reasoning` or `rdfs-core` leaves them out.

`shacl-w3c,unguarded` is what the conformance suites of the W3C run with.

### pySHACL

`pyshacl` has the results of pySHACL where it differs from the standard. Each difference is a named one with a test
against pySHACL itself, in the version that the documentation names. Bugs of pySHACL are not among them.

## Not part of this

**Whether an ontology is within an OWL profile** is a question about the input, and `owl2-rl` cannot mean
both that and rules to run. That check will have an option of its own.

## Alternatives

- **`--rules` for names and files, and `--shacl-profile` for SHACL.** Two switches with nearly the same meaning, and
  a third one for the next standard.
- **A list that replaces all defaults.** `--profile pyshacl` would switch reasoning off, which nobody expects.
- **`strict` for the letter of the standard.** `--strict` is about contradictions in the data.
- **One name for each combination.** With three groups there are too many.

## Consequences

- `--rules rdfs` ends with an error, as there is no such file. All guides, the Python and Node packages, the scripts and
  the messages that name a set change in the same step.
- Rules of a file run together with OWL 2 RL unless somebody says otherwise. This can infer more than before.

| Slice | What it adds |
| --- | --- |
| 1 | `--profile` with the first group, and `--rules` for files alone |
| 2 | The complete list of differences, `guarded` and `unguarded` |
| 3 | `pyshacl`, together with the step in which pyshacl-turbo uses this engine |
