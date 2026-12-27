---
title: Equal literal values
permalink: /architecture/equal-literal-values/
nav_order: 35
grapharch:
  subject: urn:inference-engine:docs:equal-literal-values
---
# ADR 0021: Equal literal values

Status: Accepted. Implemented.

## Context

`"1"^^xsd:integer`, `"01"^^xsd:integer` and `"1.0"^^xsd:decimal` are three terms with one
value. OWL 2 RL has two rules about this. `dt-eq` makes literals with the same value equal
(`owl:sameAs`), and `dt-diff` states of literals with different values that they are
different (`owl:differentFrom`).

[ADR 0017](0017-owl2-rl-beyond-the-relational-core.md) has part of the second rule: two
literals with different values are never made equal, and a fact that would do so is
reported. Literals with the same value only become equal if something else makes them so,
such as a functional property.

Before this decision, nothing was derived from these facts, which it would be with one
spelling in both places:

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

**What the same number is** depends on the numeric identity policy, which
`--numeric-identity` selects:

| Policy | Option | Numbers that are equal |
| --- | --- | --- |
| `XsdStrict` | `xsd-strict` | Those with the same value and the same written datatype: `"01"` and `"1"` as `xsd:integer`, but not `1` as `xsd:int` and as `xsd:integer` |
| `XsdValueSpaces`, the default | `xsd-value-spaces` | Those with the same value in XSD 1.1. `xsd:decimal`, the types derived from it and `owl:rational` share one value space; `xsd:float` and `xsd:double` have their own |
| `ExactNumber` | `exact-number` | Those with the same exact value, whatever their datatype: `1` as `xsd:integer`, `xsd:float` and `xsd:double`. `0.1` as `xsd:decimal`, `xsd:float` and `xsd:double` are still three numbers, since the last two are rounded |

`0.0` and `-0.0` of `xsd:double` are one number for `ExactNumber` only.

Legra has the same three policies. Both take them from one type, `NumericIdentityPolicy` in
the shared crate `rdf-reasoning`, so that the names, the meaning and the tests cannot drift
apart. The default can differ: Legra has `ExactNumber`. Here it is `XsdValueSpaces`, as this
is what `dt-eq` says. OWL 2 RL does not entail that `1` as `xsd:integer` and as `xsd:double`
are the same, so with another policy the run is not OWL 2 RL, and the run metadata names the
policy. The check that two literals cannot be equal uses the policy too.

**Other values** do not depend on the policy. They have the value identity of XSD 1.1 and
RDF 1.2, as `rdf_reasoning::RdfSelectedValue` has it:

- `12:00:00Z` and `13:00:00+01:00` are the same moment, but not the same value.
- An ill-typed literal, one that was too large to look at, and one with a datatype that is
  not in the map, have no known value. Each equals only itself.

**When.** Rules make no new literals, so the classes are worked out once, after loading and
before the first round. The literals of recognized datatypes are sorted by a stable hash of
their value, and those with the same hash are compared by value. A hash only brings
candidates together; it never decides. This is one more source of pairs for the existing
step. Numbers of the decimal value space are hashed by their digits, without zeros that make
no difference, so most literals are never interpreted. Text is only looked at if the input
has text of two datatypes, as it is its own value.

**Datatypes of an exact number.** With `ExactNumber` one value can be in the datatypes of
several value spaces. RDFS typing then puts each spelling in the datatypes of all of them.
Otherwise the literal that represents the others would be in a datatype that does not have it,
and `check` would report a contradiction that is not there.

**Proofs.** The premises of `dt-eq` are pairs of a literal and its value, not triples. The
shared crate has the clause for every datatype of the catalogue (`OwlDatatypeRuleId`), and the
library a kind of evidence that names the rule and the two literals (`Evidence::EqualValues`).
A store that knows such pairs gives them to the reasoner with
`ReasoningStore::next_equal_values`. For any other store no two literals are equal by their
value.

**Only if a rule can tell.** Equal values change a result only where a rule meets one
literal twice: a variable that is the object of two premises, or an object that the data
gives to a rule, as `owl:hasValue` does. A rule that copies an object into another fact
can tell as well, since the input can have that fact with another spelling, which must then
not be repeated (section 3). An example is `rdfs:subPropertyOf`. Which rules those are follows
from their definitions (`RuleSelection::value_rules`). If the terms that these rules read do not
occur in the input, nothing is sorted. Otherwise a run without two spellings of one value
pays for the sort and nothing else. The `expanded` output has every spelling, so for that
form the literals are always sorted.

**Shapes can tell too, if they see inferred facts** ([ADR 0025](0025-shacl-validation.md)): `sh:hasValue 5` asks for a
value, and `sh:maxCount 1` counts them. So the literals are also sorted for a run with `--shapes-on inferred`, and
a report does not depend on the form of the output or on other rules of the run. A value that only the
shapes name is looked up among the literals of each graph. It does not become one of them, so the facts are the
same with and without shapes. Shapes on stated facts compare terms, as SHACL says. A query in a shape is treated
in the same way, also for values that it calculates. One case is left out: a text with a datatype such as `xsd:token`
that only a calculation makes does not find the string in the data, since every text would have to be compared for that.

A report shows the spelling that inferred facts have (section 3), also in its messages. The literal that stands for the
others within the engine is the one that was read first, so it would depend on the order of the input.

### 2. `dt-diff` is not written

`n` literals with different values have `n²` facts `owl:differentFrom`. Every use of such a
fact is there already: the values of a literal decide whether it can be equal to another
one. No output form writes them, also not `expanded`, and the documentation says so. This is
for literals of every datatype. Two IRIs can be different names for one thing, so there
`owl:differentFrom` does say something. No other rule derives it. The input can have it,
also for literals of unknown datatypes, and it is kept and checked as before.

### 3. The output keeps the spelling of the data

**A fact is not repeated for another spelling of its value.** By the rules, `:h :age 9`
and an unrelated `"09"^^xsd:integer` entail `:h :age 09` as well. This adds no information,
and a file with prices as `1.5` and `1.50` would come back with both for each of them.

| Output | What it has |
| --- | --- |
| `linked`, `compact` | A fact of the input keeps its spelling. An inferred fact has one spelling: of those in the input, the first by its text |
| `expanded` | Every spelling that occurs in the graph, which is what OWL 2 RL entails |

The same holds for literals that another fact makes equal. Before, `linked` and `compact`
wrote their facts once for each spelling, so such output is now smaller.

If a name equals a value, `linked` has a link from the name to one spelling. `compact` writes
the name in place of the value, so it has a link to each spelling. The others would otherwise be
lost, and `expanded` would not follow from it. These links are the only inferred facts there
that differ in nothing but a spelling.

Two facts of the input that differ only in the spelling stay two facts, in all forms. The
run does not decide which one the author meant.

A line on stderr counts the values that are written in several ways, after the line about
combined names, and `--quiet` leaves it out. It is no finding: the data is not wrong.

### 4. Names that become equal

Members with the keys `7` and `7.0` are combined. The notice about combined names says why,
and does not show the value.

## Alternatives

- **Rewrite literals to a canonical form while loading.** Simple and fast, but the output
  could not give back what the author wrote, and `1` as `xsd:int` and as `xsd:integer`
  would lose their datatypes, which RDFS typing needs.
- **Write every spelling by default.** Closest to the rule table. It repeats facts that
  every reader who knows the datatype already has.
- **An option that turns this off.** Not planned. `--rules` without `owl-equality` does so.
- **`ExactNumber` as the default**, as in Legra. It finds more in data that mixes integers
  with doubles. It also combines names for a reason that the standard does not give.

## Tests

- The four rows of the table in the context, and each with the same spelling twice, give
  the same consequences.
- Random graphs with several spellings: `expanded` equals the naive evaluation of the
  rules with `dt-eq` as given facts, with 1 and 5 workers and with `--max-memory 1`.
- `linked` and `compact` have no two inferred facts that differ only in a spelling, but for
  the links of `compact`, and `expanded` follows from each of them.
- A table of pairs of numbers with the answer of each policy, in the shared crate. Legra and
  this engine both run it.
- Random data and shapes with several spellings: the same report for every form of the output, for `check` and with a
  rule file, and the same facts with and without shapes.
- Pairs that must stay apart under every policy: two moments in different time zones,
  ill-typed literals, and unknown datatypes.
- Two different values with the same hash stay apart, with a hash that is made to collide.
- Proofs in the library name `dt-eq`.

## Measured

In processor time, against the release before (0.1.49). Each figure is a median of runs that
alternated between the two, on a shared machine whose runs differ by a few percent among
themselves.

| Data | Before | Now |
| --- | --- | --- |
| 1 million statements in which no rule can tell | 3.14 s | 3.17 s |
| 1.1 million statements in which no rule can tell | 2.91 s | 2.91 s |
| 1 million statements with a key, whose values each have one spelling | 3.63 s | 3.74 s |

The goals were no difference for the first two, and at most 5% for the last, which takes 3 to 4%
more. Interpreting every number to hash its value took 8%. The digits are enough for that, as
section 1 says. So canonical forms need no treatment of their own. Input that does have values
with several spellings takes longer, as more names become equal: 19% if that combines 1% of
the members.
