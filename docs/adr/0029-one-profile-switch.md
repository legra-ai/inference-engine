---
title: One switch for profiles
permalink: /architecture/profiles/
nav_order: 43
grapharch:
  subject: urn:inference-engine:docs:profiles-design
---
# ADR 0029: One switch for profiles

Status: Accepted. Nothing is implemented yet. Changes [ADR 0014](0014-command-line-defaults.md), [ADR 0023](0023-running-sparql-rl-rules.md),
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
| What to infer | `owl2-rl`, `rdfs12`, and the sets they consist of, such as `owl-equality` | They add up | `owl2-rl` |
| | `no-reasoning`: none of these rules | Alone in its group | |
| How to read SHACL | `shacl12`, `pyshacl-0.40.2` | One of them | `shacl12` |
| Likely mistakes in shapes, with `shacl12` | `guarded`, `unguarded` | One of them | `guarded` |

- **Without `--profile`, everything that adds something is on**: all reasoning, the shapes and rules among the inputs,
  the guards and the report. A profile is for those who want less, or something else. Only what excludes
  a default is off, such as `pyshacl-0.40.2`.
- **A name replaces the default of its own group, and no other.** `--profile pyshacl-0.40.2` still has the rules of OWL 2 RL.
- Names are separated by commas, or the option is repeated. The order means nothing.
- Two names that exclude each other are an error, which says so. `guarded` and `unguarded` exclude `pyshacl-0.40.2`, as
  pySHACL has its own rules for what it refuses.
- The metadata of a run and the validation report name the whole selection, with the defaults. Two runs
  that differ can then be explained.
- The library has the same groups with the same defaults, as types and not as text.

```sh
inference-engine data.ttl                              # OWL 2 RL, SHACL 1.2, guarded
inference-engine data.ttl --profile rdfs12
inference-engine check data.ttl --profile pyshacl-0.40.2
inference-engine check data.ttl --profile unguarded
inference-engine data.ttl --rules my-rules.srl         # with OWL 2 RL
inference-engine data.ttl --rules my-rules.srl --profile no-reasoning
```

### Names

**The name of a standard or a product has its version, and there is a short name without it.** `shacl` stands for the
version that this engine follows today, so it can mean a newer one after an upgrade. `shacl12` never means anything else. These are the names, with their tokens in
[conformance-profiles](https://ekgf.org/conformance-profiles/), which the metadata of a run has:

| Name | Short | Tokens |
| --- | --- | --- |
| `rdfs12` | `rdfs` | `rdfs12` |
| `owl2-rl` | | `owl2-rl-rdf-rules-rdfs`. There, `owl2-rl` is the language, which says what an ontology can have |
| `shacl12` | `shacl` | One for each part that this engine has, such as `shacl12-core`. `shacl12-union` stands for all six, and would claim too much |
| `pyshacl-0.40.2` | `pyshacl` | `compat-pyshacl-0.40.2` |

- **There is one version of each at a time.** When this engine follows a newer one, the new name takes the place of the old one.
- **A version that this engine does not have is an error that says which one there is.** So a script with the full name
  stops after an upgrade, and does not get other results without anybody noticing.
- **The full names are recommended**, and the guides use them. The short ones are for those who want upgrades by themselves, or do
  not mind which version it is. They give no warning.
- A short name and its full name are the same, so both together are no error. The metadata always has the version.
- `guarded`, `unguarded`, `no-reasoning` and the parts of rule sets, such as `rdfs-core`, are names of this engine. They have
  no version of their own. The metadata has the version of the engine.
- The table is in one place of the code, and moves to conformance-profiles once that has short names, too. The tokens of
  drafts can still change.

### Files with rules

The rules of a file are added to those of the profile. The rule language is known from the file, so
SPARQL RL, N3 and others need no profile. A value of `--rules` is always a file, whatever its name is.

### Likely mistakes

SHACL gives these a meaning, and hardly anyone writes them on purpose:

| | `guarded` | `unguarded` | `pyshacl-0.40.2` |
| --- | --- | --- | --- |
| The condition of a rule names a shape that nobody describes, or is `[]` | No SHACL rule runs | The rule runs for all target nodes | Refused |
| Another expression is `[]`, except for targets | Refused | It gives nothing | Ends with an internal error for `sh:expression` and `sh:object` |

The last column is what pySHACL 0.40.2 does. The conformance suites of the W3C run with `unguarded`.

The first step of the implementation is a search of the code, and of the cases that conformance suites expect to fail, for
other places where this engine leaves the letter of SHACL 1.2. Each becomes a guard, a mistake to repair, or a
line in the documentation. Already known are:

- **A result that SHACL counts more than 1,000 times** is there 1,000 times, with a note that has the number. With
  `unguarded` such a report is an error instead, as it would not be complete. The number can be larger than
  any disk has room for.
- **Contradictions that the rules find** are in the same report, with every way to read SHACL. They come from what is
  inferred. `no-reasoning` and `rdfs-core` leave them out, so `pyshacl-0.40.2,no-reasoning` is what compares with a plain
  run of pySHACL.
- **`owl:imports` and `sh:shapesGraph` are not followed**, and each named graph is checked by itself
  ([ADR 0025](0025-shacl-validation.md)).

**`$this`, `$value` and the parameters of a query are no guard.** They have their value everywhere in the query. The draft of
19 November 2026 defines pre-binding with a function that replaces "each occurrence Y of a Basic Graph Pattern, Property Path
Expression, Graph(Var, pattern)" by a join with the values. By that text, a `FILTER` outside of a `SELECT` that does not return
the variable has no value for it. Whether this is meant is an open question to the working group. Until it is answered there is one
behaviour. pySHACL refuses such a query.

### pySHACL

`pyshacl-0.40.2` works as pySHACL does where that differs from the standard.

- **Mistakes of pySHACL are not copied**: a result that contradicts its own documentation, its code or the standard that it
  claims to follow. Everything else is.
- **Where pySHACL crashes or gives no result, this engine can do better**, such as for `sh:expression []`.
- Each difference has a name and a test against pySHACL itself, in the version of the token.

## Not part of this

**Whether an ontology is within an OWL profile** is a question about the input, and `owl2-rl` cannot mean
both that and rules to run. That check will have an option of its own.

## Alternatives

- **`--rules` for names and files, and `--shacl-profile` for SHACL.** Two switches with nearly the same meaning, and
  a third one for the next standard.
- **A list that replaces all defaults.** `--profile pyshacl-0.40.2` would switch reasoning off, which nobody expects.
- **`strict` for the letter of the standard.** `--strict` is about contradictions in the data.
- **One name for each combination.** With three groups there are too many.

## Consequences

- `--rules rdfs` ends with an error that names `--profile rdfs12`. All guides, the Python and Node packages, the scripts and
  the messages that name a set change in the same step.
- Rules of a file run together with OWL 2 RL unless somebody says otherwise. This can infer more than before.

| Slice | What it adds |
| --- | --- |
| 1 | `--profile` with the first group, and `--rules` for files alone |
| 2 | The complete list of differences, `guarded` and `unguarded` |
| 3 | `pyshacl-0.40.2`, together with the step in which pyshacl-turbo uses this engine |
