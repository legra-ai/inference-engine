---
title: One rule program form
permalink: /architecture/one-rule-program-form/
nav_order: 30
grapharch:
  subject: urn:inference-engine:docs:one-rule-program-form
---
# ADR 0016: One rule program form

Status: Accepted.

## Context

The engine had a clause type for each family of shared rules: structural rules,
literal typing, occurrence typing, proposition construction and datatype
conflicts. Each had a fixed number of premises, at most two for structural rules,
and at most six variables. The shared catalogue of `rdf-reasoning` has OWL 2 RL
clauses with up to five premises, and SHACL rules and Datalog of users have any
number. The command's store evaluated rules of any length already, but had its own
copy of the rule form.

## Decision

Every rule that the engine executes is compiled once into one form,
`RuleProgram`, from a program of `datalog-structural-model`:

- The program is validated and stratified by the shared model. Each literal, term
  and head form is matched exhaustively. A program that uses a feature the engine
  does not have is refused with `ProgramError`, which names the rule and the
  feature. Nothing is ever left out.
- A rule has any number of premises and variables, and constants in any position.
  Rules without premises are facts. Strata are kept in their order; each one is
  closed before the next starts.
- Constants are resolved in a store once per run. Variables are numbered, and a
  match is one row of values.
- A program over the triples of a graph is public. The phases that read other
  relations, literal metadata or term occurrences, compile their shared
  definitions to the same form with a signature that names those relations.

The library evaluates a rule with one push join for any number of premises. Partial
matches that probe the same rows share one probe; a few probes run ahead. A round
is semi-naive for each premise position: for the added rows of premise `i`, the
premises before it read the earlier view and those after it the current one, so a
match is found once. The command's store evaluates the same rules on its runs.

A proof names the rule, from the catalogue or by its position in the caller's
program, and has the facts of all premises in rule order. The facts are the
premises grounded by the match, so they derive the conclusion; a proof goes to the
store with its conclusion and is not kept by the engine.

### Where further features go

- Negation, implemented: a negated premise is checked when all its variables are bound. Its
  relation is complete then, because stratification puts it in an earlier stratum.
- Aggregation: like negation, it reads complete relations of earlier strata, and
  binds its result as a premise binds variables.
- Term creation: a variable that gets a value after the premises match and before
  the head is made. Triple terms in the head of `grdfs14` work this way.

[ADR 0023](0023-running-sparql-rl-rules.md) has the design of these for the rules of users. It also
adds what positive rules there need: constants that are literals, blank nodes or triple terms,
heads with several triples, and premises that look into triple terms.

## Consequences

`Premises` is a list, and `Evidence::Rule` names a `RuleReference`. The
`Unsupported…` errors of each family are replaced by one `ProgramError`. The
command still keeps no proofs, and its default output does not change.
