---
title: OWL 2 RL beyond the relational core
permalink: /architecture/owl2-rl-beyond-the-relational-core/
nav_order: 31
grapharch:
  subject: urn:inference-engine:docs:owl2-rl-beyond-the-relational-core
---
# ADR 0017: OWL 2 RL beyond the relational core

## Context

[ADR 0016](0016-one-rule-program-form.md) gives rules one form: premises that match, and facts that follow. Three groups of rules in
tables 4 to 9 of [OWL 2 RL](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules) do not fit in it
as they are. Rules about equality derive `n²` links for `n` equal terms, and repeat each fact for every name. Some rules have as many
premises as an `rdf:List` has members. Others conclude `false`: they find contradictions.

The rules of users also need negation, new terms and an order.

## Decision

### Equality uses representatives

The store keeps one representative for each class of equal terms, and rules only read representatives. The block `owl-equality` owns
every rule that makes terms equal, keys and restrictions to one value included.

- Without contradictions, the result is what the rules of the standard entail.
- **The default output, `linked`, never grows with the square of a class.** It has the input as it was written, each fact under one name, and links to that name. `compact` writes
  everything once. `expanded` has every fact for every name, and follows from the other two.
- The internal representative is never shown. The name in the output does not depend on the order of the statements.
- Each graph has its own classes.
- Data in which nothing can be equal does not pay for equality.
- **Terms that cannot be equal stay apart**, and the statement that would join them is reported. The number of workers does not
  change which ones.
- A run says on stderr which properties and keys combined names, and never shows the shared value. This is no finding.
- A key can have any number of properties. A member without a value for one of them is equal to no other, and a key without
  properties makes nothing equal.
- With proofs, a run of the library replaces no fact. Every fact about a representative is the conclusion of a rule.

### Lists become ordinary rules

The engine reads each list and makes ordinary rules from it.

- **A malformed list is reported and not used.** Nothing follows from any part of it. The finding is a violation. A run that infers goes on
  without the list, and `--strict` makes it an error.
- A property chain with more than 32 properties is not used either, and is a warning.
- A store can evaluate many lists together, with the same results.

### Contradictions are findings, not facts

The block `owl-consistency` has the rules that conclude `false`. A match of one cannot become a fact.

- They are applied once, to the finished closure.
- **A tolerant run withholds nothing**: it reports each match and keeps all facts, as no rule says which is wrong. Only equality is different, as above.
  A strict run fails, with the same message for any number of workers.
- One contradiction is one finding. Not every pair of a list is reported, but nothing with a match is without a finding.
- The maximum 0 or 1 of a restriction is compared as a number and not as text. A store that cannot tell the number ends the run with an error.

### Negation, new terms and order are strata

- A `NOT` reads relations of a lower stratum.
- A created term is determined by its rule and the values that matched, so workers, spilling and repeated runs of the rule make the same term. The limits
  of a run end recursion through new terms.
- The order of rules in SPARQL RL becomes an order of strata.

[ADR 0023](0023-running-sparql-rl-rules.md) owns the details for SPARQL RL, and [ADR 0026](0026-shacl-inference-rules.md) the order of rules in SHACL.

### Cyclic rules are joined by intersection

A rule whose premises form a cycle is joined by intersecting sorted runs, one variable at a time, and any other rule by binary joins.

### The default has every complete block that cannot grow quadratically

Rules are selected as blocks, which combine by union and bring the blocks that they need. The default has all blocks of this kind. [ADR 0022](0022-the-name-owl2-rl.md) decides which selection is called `owl2-rl`.

## Alternatives

- **Equality as ordinary rules** is quadratic in memory and time. It is what a store without representatives gets.
- **Combined names in the quality report.** Nothing is wrong with them, and any result makes `sh:conforms` false.
- **Leaving out groups of a key within larger ones, or with equal members.** With a contradiction, other statements are then reported.
- **Binary joins for cyclic rules** are many times slower when some terms have very many facts.

## Consequences

- Equality is code beside the rules, as datatypes are.
- A query over the default output has to follow the links.
- Among contradicting equalities, the order of the input decides which are kept. If the terms do not fit in memory, none are made equal, and
  the run reports that. If a difference only follows later, it is reported and the terms stay equal.
- Data that gives a functional property two different values has findings by default, and so does a member of two disjoint classes.

[Equal terms and values](../design/equality.md) and [OWL 2 RL rules about lists and contradictions](../design/owl-rules.md) explain how it works.
