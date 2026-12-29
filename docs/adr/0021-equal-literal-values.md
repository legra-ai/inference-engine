---
title: Equal literal values
permalink: /architecture/equal-literal-values/
nav_order: 35
grapharch:
  subject: urn:inference-engine:docs:equal-literal-values
---
# ADR 0021: Equal literal values

## Context

`"1"^^xsd:integer`, `"01"^^xsd:integer` and `"1.0"^^xsd:decimal` are three terms with one value. OWL 2 RL has two rules about this:
`dt-eq` makes literals with the same value equal (`owl:sameAs`), and `dt-diff` states that literals with different values are different
(`owl:differentFrom`).

Files from different tools write numbers and dates differently. Comparing only the text misses conclusions and contradictions:

| Data | What follows |
| --- | --- |
| `:a :code 1` and `:b :code 01`, `:code` inverse functional | `:a` and `:b` are the same |
| Members with the key values `7` and `7.0` | They are the same |
| `:e :size 05`, and a class with `owl:hasValue 5` for `:size` | `:e` is in the class |
| `:g :likes 3` and `:g :hates 03`, disjoint properties | A contradiction |

## Decision

### Literals with the same value are one term

With the block `owl-equality`, literals with the same value are one class of equal terms for every rule, with one representative
([ADR 0017](0017-owl2-rl-beyond-the-relational-core.md)).

- **Which numbers are the same is a policy.** The type `NumericIdentityPolicy` of the crate `rdf-reasoning` owns the policies, with their
  names and their meaning. This engine defines none of its own. `--numeric-identity` selects one, and the check that two literals cannot be equal uses the same one.
- **The default is `xsd-value-spaces`**, as this is what `dt-eq` says. With `xsd-strict` or `exact-number` the run is not OWL 2 RL,
  and the metadata names the policy.
- **Other values do not depend on the policy.** They have the value identity of XSD 1.1 and RDF 1.2. `12:00:00Z` and `13:00:00+01:00` are the same
  moment, but two values.
- A literal without a known value equals only itself: an ill-typed one, one that is too large to check, and one with a datatype that is not recognized.
- A hash never decides that two literals are equal.
- If no rule, output or shape can tell two spellings apart, a run does not compare values.

### No `owl:differentFrom` between values is written

No form of the output has the facts of `dt-diff`, also not `expanded`. The values themselves decide whether two literals can be equal, and a
statement that would make different values equal is reported. `owl:differentFrom` in the input is kept and checked.

### The output keeps the spelling of the data

- A statement of the input keeps its spelling. Two that differ only in the spelling stay two.
- In `linked` and `compact`, an inferred fact has one spelling of those in the input. It is not there if the input says the same with another spelling.
- `expanded` has every spelling that occurs in the graph.
- That a value has several spellings is no finding, as the data is not wrong. A line on stderr counts such values.

### Shapes see what the rules see

Shapes on inferred facts take equal values as one, and the report has the same spelling as inferred facts. A value that only a shape names does not become a term of the graph, so shapes change no facts. Shapes on stated facts compare terms, as SHACL says
([ADR 0025](0025-shacl-validation.md)).

## Alternatives

- **Rewriting literals to a canonical form while loading.** The output could not give back what the author wrote, and `1` as `xsd:int` and as
  `xsd:integer` would lose their datatypes, which RDFS typing needs.
- **Every spelling by default.** This is closest to the rule table, but repeats facts that every reader who knows the datatype already has.
- **An option that turns this off.** Leaving out `owl-equality` does so.
- **`exact-number` as the default.** It finds more in data that mixes integers with doubles, but combines names for a reason that the standard
  does not give.
- **The facts of `dt-diff` in `expanded`.** There are `n²` for `n` values, and they say nothing that the values do not.

## Consequences

- Names can become equal because of a value. The notice about combined names says why, and does not show the value.
- A text with a datatype such as `xsd:token` that only a query in a shape calculates does not match the same text in the data.

[Design](../design/equality.md#equal-values) explains how it works.
