---
title: Equal literal values
permalink: /architecture/equal-literal-values/
nav_order: 35
grapharch:
  subject: urn:inference-engine:docs:equal-literal-values
---
# ADR 0021: Equal literal values

Status: Proposed. Not implemented.

## Context

`"1"^^xsd:integer`, `"01"^^xsd:integer` and `"1.0"^^xsd:decimal` are three terms with one
value. OWL 2 RL has two rules about this. `dt-eq` makes literals with the same value equal
(`owl:sameAs`), and `dt-diff` states of literals with different values that they are
different (`owl:differentFrom`).

[ADR 0017](0017-owl2-rl-beyond-the-relational-core.md) has part of the second rule: two
literals with different values are never made equal, and a fact that would do so is
reported. Literals with the same value only become equal if something else makes them so,
such as a functional property.

Release 0.1.45 therefore derives nothing from these facts, which it would with `1` in both
places:

| Data | What is missed |
| --- | --- |
| `:a :code 1` and `:b :code 01`, `:code` inverse functional | `:a` and `:b` are the same |
| Members with the key values `7` and `7.0` | They are the same |
| `:e :size 05`, and a class with `owl:hasValue 5` for `:size` | `:e` is in the class |
| `:g :likes 3` and `:g :hates 03`, disjoint properties | A contradiction, so `check` finds nothing wrong |

Files from different tools write numbers and dates differently, so this is most likely
where data from several sources is combined.

## Decision

### 1. Literals with the same value match

With the block `owl-equality`, literals with the same value are one term for every rule.
They are a class of equal terms like any other, with one representative.

**What the same value is.** The value identity of XSD 1.1 and RDF 1.2, as
`rdf_reasoning::RdfSelectedValue` has it. Nothing is compared here that it does not
compare. In particular:

- Numbers are equal across `xsd:decimal` and the types derived from it. `xsd:float` and
  `xsd:double` have value spaces of their own, so `"1"^^xsd:double` equals neither
  `"1"^^xsd:integer` nor `"1"^^xsd:float`.
- `12:00:00Z` and `13:00:00+01:00` are the same moment, but not the same value.
- `0.0` and `-0.0` are different values of `xsd:double`.
- An ill-typed literal, one that was too large to look at, and one with a datatype that is
  not in the map, have no known value. Each equals only itself.

**When.** Rules make no new literals, so the classes are worked out once, after loading and
before the first round. The literals of recognized datatypes are sorted by a stable hash of
their value, and those with the same hash are compared by value. A hash only brings
candidates together; it never decides. This is one more source of pairs for the existing
step.

**Proofs.** `rdf-reasoning` has `dt-eq` and `dt-diff` for numbers only (`OwlNumericRuleId`),
and this engine does not use them. Their premises are pairs of a literal and its value, not
triples. The shared crate gets the same clause for every datatype of the catalogue, and the
library a kind of evidence that names the two literals. This comes first.

**Only if a rule can tell.** Equal values change a result only where a rule meets one
literal twice: a variable that is the object of two premises, or an object that the data
gives to a rule, as `owl:hasValue` does. Which rules those are follows from their
definitions, as in `RuleSelection::read_terms`. If the terms that these rules read do not
occur in the input, nothing is sorted. Otherwise a run without two spellings of one value
pays for the sort and nothing else.

### 2. `dt-diff` is not written

`n` literals with different values have `n²` facts `owl:differentFrom`. Every use of such a
fact is there already: the values of a literal decide whether it can be equal to another
one. No output form writes them, also not `expanded`, and the documentation says so.

### 3. The output keeps the spelling of the data

**A fact is not repeated for another spelling of its value.** By the rules, `:h :age 9`
and an unrelated `"09"^^xsd:integer` entail `:h :age 09` as well. This adds no information,
and a file with prices as `1.5` and `1.50` would come back with both for each of them.

| Output | What it has |
| --- | --- |
| `linked`, `compact` | A fact of the input keeps its spelling. An inferred fact has one spelling: of those in the input, the first by its text |
| `expanded` | Every spelling that occurs in the graph, which is what OWL 2 RL entails |

The same holds for literals that another fact makes equal. Today `linked` and `compact`
write their facts once for each spelling, so this makes such output smaller.

Two facts of the input that differ only in the spelling stay two facts, in all forms. The
run does not decide which one the author meant.

A line on stderr counts the values that are written in several ways, after the line about
combined names, and `--quiet` leaves it out. It is no finding: the data is not wrong.

### 4. Names that become equal

Members with the keys `7` and `7.0` are combined from now on. The notice about combined
names says why, as it does today, and does not show the value.

## Alternatives

- **Rewrite literals to a canonical form while loading.** Simple and fast, but the output
  could not give back what the author wrote, and `1` as `xsd:int` and as `xsd:integer`
  would lose their datatypes, which RDFS typing needs.
- **Write every spelling by default.** Closest to the rule table. It repeats facts that
  every reader who knows the datatype already has.
- **An option that turns this off.** Not planned. `--rules` without `owl-equality` does so.

## Tests

- The four rows of the table in the context, and each with the same spelling twice, give
  the same consequences.
- Random graphs with several spellings: `expanded` equals the naive evaluation of the
  rules with `dt-eq` as given facts, with 1 and 5 workers and with `--max-memory 1`.
- `linked` and `compact` have no two inferred facts that differ only in a spelling, and
  `expanded` follows from each of them.
- Pairs that must stay apart: `1` as integer and as double, two moments in different time
  zones, signed zeros, ill-typed literals, and unknown datatypes.
- Two different values with the same hash stay apart, with a hash that is made to collide.
- Proofs in the library name `dt-eq`.

## To be measured

These are goals, not results. In processor time, against the release before:

- no difference for data in which no rule can tell;
- at most 5% more for 1 million statements with a key, whose values each have one spelling.

If the second is not reached, only literals that can have another spelling get sorted: most
values are written in canonical form, and those need a look only if others are not.
