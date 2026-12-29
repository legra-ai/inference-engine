---
title: One rule program form
permalink: /architecture/one-rule-program-form/
nav_order: 30
grapharch:
  subject: urn:inference-engine:docs:one-rule-program-form
---
# ADR 0016: One rule program form

## Context

Rules come from several places: the shared catalog of `rdf-reasoning`, whose OWL 2 RL clauses have up to five premises,
and the SHACL rules and Datalog of users, which have any number. The library evaluates them over a store of any kind, and
the command over a store of its own. A form of rule for each family, or for each store, would limit what a rule can have,
and would let two copies of a rule differ.

## Decision

- **Every rule that the engine executes is compiled into one form, `RuleProgram`**, from a program of
  `datalog-structural-model`. The library and the command evaluate the same compiled rules.
- **The shared model validates and stratifies the program.** Strata keep their order, and each one is closed before the
  next one starts.
- **Nothing is ever left out.** A program that uses a feature the engine does not have is refused with `ProgramError`,
  which names the rule and the feature.
- **A rule has any number of premises and variables**, and constants in any position. A rule without premises is a fact.
- **A program over the triples of a graph is public.** The phases of the engine that read other relations, such as the
  metadata of literals or the places of terms, compile their shared definitions to the same form, with a signature that
  names those relations.
- **A proof names the rule**, from the catalog or by its position in the caller's program, and has the facts of all
  premises in the order of the rule. They are the premises grounded by the match, so they derive the conclusion. A
  negated premise has no fact in it.
- **The engine keeps no proofs.** It hands each one to the store together with its conclusion. The store of the command
  does not keep them either, since nothing reads them.
- **Features extend this form, and each has one place in it:**
  - A negated premise is checked when all its variables are bound. Stratification puts its relation in an earlier
    stratum, so that is complete then.
  - An aggregation reads complete relations of earlier strata too, and binds its result as a premise binds variables.
  - A new term is a variable that gets its value after the premises match and before the head is made.

[ADR 0023](0023-running-sparql-rl-rules.md) decides about these features for the rules of users.

## Alternatives

- **A clause type for each family of rules**, with a fixed number of premises and variables. Every new family needs
  another type and another evaluation, and rules of users have no such limit.
- **A form of its own for the store of the command.** Then there are two definitions of each rule.

## Consequences

- `Premises` is a list, and `Evidence::Rule` names a `RuleReference`.
- One error type, `ProgramError`, covers all families of rules.
- A new feature of the shared model is refused until this form has it.

[Design](../design/rounds.md#how-a-program-is-evaluated) explains how a program is evaluated.
