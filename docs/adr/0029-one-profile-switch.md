---
title: One switch for profiles
permalink: /architecture/profiles/
nav_order: 43
grapharch:
  subject: urn:inference-engine:docs:profiles-design
---
# ADR 0029: One switch for profiles

## Context

A run has choices with names: what to infer, how to read SHACL, and what to do with likely mistakes in shapes. Files with rules of the
user are something else. If one option takes both and a file replaces the default rules, those who want both have to know which names to add.

By default the engine does not follow the letter of SHACL 1.2 everywhere, so that a mistake in the shapes does not lead to wrong facts, or
to a check that finds nothing. People who compare tools want the letter. Others want the results of pySHACL. A switch for each question would be
one more thing to learn each time.

## Decision

**`--profile` selects everything that has a name. `--rules` is only for files.**

| Group | Names | Together? | Default |
| --- | --- | --- | --- |
| What to infer | `owl2-rl`, `rdfs12`, and the sets they consist of, such as `owl-equality` | They add up | `owl2-rl` |
| | `no-reasoning`: none of these rules | Alone in its group | |
| How to read SHACL | `shacl12`, `pyshacl-0.40.2`, or `no-shacl`: not at all | One of them | `shacl12` |
| Likely mistakes in shapes, with `shacl12` | `guarded`, `unguarded` | One of them | `guarded` |

- **Without `--profile`, everything that adds something is on**: all reasoning, the shapes and rules among the inputs, the guards and the
  report. A profile is for those who want less, or something else. Only what excludes a default is off.
- **A name replaces the default of its own group, and no other.** `--profile pyshacl-0.40.2` still has the rules of OWL 2 RL.
- **Names are separated by commas, or the option is repeated.** The order means nothing.
- **Two names that exclude each other are an error.** `guarded` and `unguarded` exclude `pyshacl-0.40.2`, as pySHACL has its own rules for
  what it refuses.
- **The metadata of a run and the validation report name the whole selection**, with the defaults.
- **The library has the same groups with the same defaults**, as types and not as text.
- **The rules of a file are added to those of the profile.** A value of `--rules` is always a file, whatever its name is. The rule language is
  known from the file.

### Names

**The name of a standard or a product has its version, and there is a short name without it.** The tokens are those of
[conformance-profiles](https://ekgf.org/conformance-profiles/), which the metadata of a run has:

| Name | Short | Tokens |
| --- | --- | --- |
| `rdfs12` | `rdfs` | `rdfs12` |
| `owl2-rl` | | `owl2-rl-rdf-rules-rdfs`. There, `owl2-rl` is the language of an ontology |
| `shacl12` | `shacl` | One for each part that this engine has, such as `shacl12-core`. `shacl12-union` stands for all six, and would claim too much |
| `pyshacl-0.40.2` | `pyshacl` | `compat-pyshacl-0.40.2` |

- **There is one version of each at a time.** A version that the engine does not have is an error that says which one there is. So a script
  with the full name stops after an upgrade, and does not get other results unnoticed.
- **The guides use the full names.** A short name follows upgrades, and gives no warning. Both together are no error.
- **All other names, such as `guarded` or `rdfs-core`, belong to this engine** and have no version of their own. The metadata has the
  version of the engine.
- **One table in the code owns the names**, until conformance-profiles has short names.

### Without SHACL

**`no-shacl` switches SHACL off.** Shapes and SHACL rules in the inputs are then only data, and `sh:entailment` asks for nothing. The other
rules still check the data.

- **Nobody can take the data for checked.** The summary and the metadata say that SHACL was off, and the report has no `sh:conforms`.
- `--shapes`, `--shapes-on`, `--conformance-disallows`, `guarded` and `unguarded` contradict it and are an error.
- `check` with `no-shacl` and `no-reasoning` has nothing to check, and ends with status 2.
- `--shapes` with files that have no shapes is no way to switch SHACL off, and the run says that they have none.

### Likely mistakes

SHACL gives these a meaning, and hardly anyone writes them on purpose:

| | `guarded` | `unguarded` | `pyshacl-0.40.2` |
| --- | --- | --- | --- |
| The condition of a rule names a shape that nobody describes, or is `[]` | No SHACL rule runs | The rule runs for all target nodes | Refused |
| Another expression is `[]`, except for targets | Refused | It gives nothing | Ends with an internal error for `sh:expression` and `sh:object` |

The last column is what pySHACL 0.40.2 does.

- **A result that SHACL counts more than 1,000 times** is there [1,000 times](0028-shacl-reports.md#results), with a note. With `unguarded` such a
  report is an error, as it would not be complete.
- **Every place where the engine leaves the letter of SHACL is a guard, a mistake to repair, or a line in the documentation.**
- **The conformance suites of the W3C run with `unguarded`.**
- **Contradictions that the rules find are in the report with every way to read SHACL.** `pyshacl-0.40.2,no-reasoning` is what compares with a
  plain run of pySHACL.
- **The values of `$this`, `$value` and parameters are no guard.** Every profile has [one behavior](0025-shacl-validation.md#evaluation).

### pySHACL

- **`pyshacl-0.40.2` works as pySHACL does where that differs from the standard**, but not where pySHACL contradicts its own documentation,
  its code or the standard that it claims to follow. Such mistakes are not copied.
- **Where pySHACL crashes or gives no result, this engine can do better.**
- **Each difference has a name, and a test against pySHACL itself** in the version of the token.

Whether an ontology is within an OWL profile is a question about the input. `owl2-rl` does not mean that, and such a check has an option of its own.

## Alternatives

- **An option of its own to switch SHACL off.** It would be a second way to say how SHACL is read, and could contradict the first.
- **`--rules` for names and files, and `--shacl-profile` for SHACL.** The next standard would need a third switch.
- **A list that replaces all defaults.** `--profile pyshacl-0.40.2` would switch reasoning off, which nobody expects.
- **`strict` for the letter of the standard.** `--strict` is about contradictions in the data.
- **One name for each combination.** With three groups there are too many.

## Consequences

- `--rules rdfs` is an error that names `--profile rdfs12`.
- Rules of a file run together with OWL 2 RL unless somebody says otherwise, so they can infer more than alone.
