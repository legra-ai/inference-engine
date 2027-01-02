---
title: Checks and findings
description: How the check command, the summary on stderr and the notes about unused statements work.
permalink: /design/findings/
parent: Design
nav_order: 11
grapharch:
  subject: urn:inference-engine:docs:findings-design
---
# Checks and findings

[ADR 0019](../adr/0019-check-command.md) has the rules for `check` and for the summary on stderr, and
[ADR 0020](../adr/0020-statements-without-effect.md) those for statements that the rules do not use. How to use them is in
[the command line](../cli.md#check-data-without-writing-facts). The terms of the report are in
[Run metadata](run-metadata.md#the-validation-report).

## What a check leaves out

`check` may skip work that cannot change a finding:

1. **Writing facts.** No fact is resolved to text or written. In a measurement with 1 million triples, not writing the inferred
   facts took 22% off the CPU time; leaving out the asserted ones too saves more.
2. **Names for equal terms.** The closure keeps one representative for each set of equal terms
   ([ADR 0017](../adr/0017-owl2-rl-beyond-the-relational-core.md)). `check` never expands a set. It does report every
   contradiction in one.

It does not leave out rules that no finding depends on. That would need a compiler that follows the rules backwards from the
checks and drops those that no check can reach. Datatype and equality checks read derived tuples too, so they count as checks.

## Equal findings

For the same inputs, rules and limits, `check` and a normal run have the same results. IRIs that depend on the run, and the
times, differ.

`--max-memory` is one of those limits: a contradiction among more equal terms than fit in memory is reported as a kind of its
own. Both commands therefore have to make that decision with the same memory.

The inputs link to the report with `dqv:hasQualityMetadata` as in a normal run; only the link from the output dataset, which
`check` does not have, is missing.

## The summary

The summary lists the first 10 results after the counts, in the order of the report, violations before warnings. Each line has
the kind of problem, the focus node, the path and the value, then what the statement contradicts and the graph, if there are
any. For a result of a shape it has the message.

Each term is tested before it is printed, with the [patterns for personal data](run-metadata.md#personal-data-in-the-metadata):

- A value that matches is replaced by the kind of personal data, as in `(withheld: e-mail address)`.
- The same holds for a focus node, since `mailto:` IRIs are common subjects. The line then still has the kind of problem and
  the path.
- A term is printed in N-Triples form, with control characters escaped, and is cut after 200 characters.

## Statements that the rules do not use

A statement is about its predicate, or for `rdf:type` about its class. That term is looked at if it is in the OWL namespace.

| Cause | Examples |
| --- | --- |
| No rule set reads the term | `owl:hasSelf`, `owl:minCardinality`, `owl:ReflexiveProperty`, `owl:disjointUnionOf` |
| Another rule set reads it | `owl:TransitiveProperty` in a run with `rdfs` alone |
| Rules do not read this value | `owl:maxCardinality` and `owl:maxQualifiedCardinality` with a value other than 0 or 1, decided as the rules do |
| Imported documents are not loaded | `owl:imports` |

What reads a term is a selected rule, the equality of representatives (`owl:sameAs`, functional and inverse functional
properties), or the handling of lists. The set of terms is derived from the selected rules, with those that a rule file of the
run names.

Never reported are ontology headers, `owl:versionInfo`, `owl:versionIRI`, `owl:priorVersion`, `owl:deprecated`, declarations such
as `owl:Class` and `owl:NamedIndividual`, annotations, and classes of nodes whose other statements have the meaning, such as
`owl:Restriction`.

### Counting

The note has the first subject of these statements as its focus node, and the term as its value. The message counts the distinct
statements. Counts are rows in scratch storage, sorted by term, cause and graph, so 100,000 statements with `owl:hasSelf` give
one note in bounded memory.

Each distinct term of a batch of input is looked at once. The statements of the batch are read only if one of its terms can be
unused, so other input costs no more than that.

The summary counts the statements in all graphs together, and lists the 10 terms with the most statements.

## How it is verified

`tests/cli_check.rs`:

- For the fixtures of the command tests and for generated graphs, the results of `check` equal those of a normal run, with several
  selections of rules.
- The same with a `--max-memory` that is too small for a contradictory set of equal terms, and with one that is large enough.
- The output has no asserted or inferred fact, also with named graphs.
- Each exit status, each refused option, and an input with the name `check`.

`tests/cli_summary.rs` covers the number of listed results, their order, each of the four kinds of personal data in a value and in
a focus node, and control characters.

`src/engine/unused/tests.rs` fails when a term of the OWL namespace is neither read by some rule set, nor listed as without
logic, nor reported. `tests/cli_unused_owl.rs` covers each cause in the default graph and in a named one, exit statuses, and many
statements with little memory.
