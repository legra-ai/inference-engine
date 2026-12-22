---
title: OWL 2 RL beyond the relational core
permalink: /architecture/owl2-rl-beyond-the-relational-core/
nav_order: 31
grapharch:
  subject: urn:inference-engine:docs:owl2-rl-beyond-the-relational-core
---
# ADR 0017: OWL 2 RL beyond the relational core

Status: Proposed. Nothing here is implemented.

## Context

The blocks `rdfs-core`, `owl-relational` and `owl-equality` run the sixty positive flat clauses of
the shared catalogue through the one rule form of [ADR 0016](0016-one-rule-program-form.md).
It is not OWL 2 RL. Four parts of the rule set of the OWL 2 profiles specification
(tables 4 to 9) are missing:

1. **Equality as rules is quadratic.** `eq-ref`, `eq-sym`, `eq-trans` and `eq-rep-*`
   derive, for a class of `n` equal terms, `n²` `owl:sameAs` facts and repeat every
   fact about one member `n` times in each position. The tests
   (`tests/owl_core.rs`, `equality_explosion`, added with the blocks) measure this.
2. **Rules driven by `rdf:List`**: `prp-spo2` (property chains), `prp-key`,
   `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`, `scm-uni`,
   `prp-adp`, `cax-adc`, `eq-diff2`, `eq-diff3`, `cls-maxc*`, `cls-maxqc*`. Their
   premise count depends on the list length.
3. **Inconsistency rules** (`eq-diff1`, `prp-irp`, `prp-asyp`, `prp-pdw`,
   `prp-npa*`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1/2`, `cax-dw`,
   `dt-not-type`): their head is `false`.
4. **Datatypes** (`dt-type*`, `dt-eq`, `dt-diff`): these stay dedicated code
   beside the rules, as for RDFS (ADR 0006, 0008).

SHACL 1.2 rules and SPARQL rules will be translated to the same rule form and need
negation, new terms and an order between rules.

## Decision

### 1. `owl:sameAs` through representatives

Equality is not evaluated by rules. A dedicated component beside the rules keeps a
union–find of terms over the immutable runs of ADR 0015:

- **Representatives.** Each class of equal terms has one representative, the
  smallest identifier in it, so the choice is deterministic and independent of
  workers. `prp-fp`, `prp-ifp` and asserted `owl:sameAs` produce *merges*, not
  facts. A merge round rewrites the runs that mention a merged term: the next run
  generation stores each triple with representatives only, and duplicates fold in
  the sorted merge. Runs stay immutable; rewriting is one more sorted pass, written
  to spill storage as every other run. The class table itself is a sorted run of
  `(member, representative)` pairs, so it is bounded by the number of merged terms
  and spills like everything else.
- **Rules see representatives only.** All other rules run unchanged on the
  rewritten runs. A rule whose premises join on equal terms then joins on one
  identifier, which removes `eq-rep-*` and `eq-trans` from the rule set.
- **Output.** By default the output **expands**: each triple over representatives
  is written once for each combination of members, which is what OWL 2 RL entails
  and what the block `owl-equality` now writes. Expansion is a streamed product at output
  time and never stored. Because the expansion can be quadratic, the command gets
  an option to write instead one triple per representative and one
  `owl:sameAs` triple per member to its representative (`n` facts for a class,
  rather than `n²` plus the copies). The library offers the same as two methods of
  the closure.
- **Proofs.** A rewritten fact has a proof over representatives. The proof of an
  expanded fact is that proof plus, for each position, the chain of merges that
  made the member equal to the representative; each merge records its own premises
  (`prp-fp`: the two triples and the functional declaration). Stored premises then
  still derive the conclusion by the rules of the specification. Merge records
  are one per merge, bounded by the number of merged terms.
- **`owl:differentFrom` and `owl:AllDifferent`.** A merge of two terms that are
  declared different is an inconsistency (`eq-diff1..3`), found when the merge is
  made, with both proofs.
- **Literals and datatypes.** Literals are never merged with each other by rules:
  equality of literal values is the datatype code's (`dt-eq`, `dt-diff`). A merge
  that makes two different literal values equal (a functional property with values
  `"1"^^xsd:integer` and `"2"^^xsd:integer`) is an inconsistency, reported by the
  datatype code; values equal by datatype (`"1"^^xsd:integer` and `"01"^^xsd:integer`)
  share a representative chosen by the value index, never by lexical form. IRIs
  and blank nodes can be equal to a literal only through `owl:sameAs` asserted
  for a literal subject, which RDF 1.2 allows; the representative is then the
  literal.

**Alternatives.**

| Approach | Space for a class of `n` | Cost | Proofs |
| --- | --- | --- | --- |
| Rules, as in `owl-equality` now | `n²` `owl:sameAs` plus `n` copies of each fact per position | Measured below; grows quadratically | Ordinary |
| Representatives, expanded output (proposed) | `n` pairs; output still `n²` when asked | One rewrite per merge round | Merge chains |
| Representatives, compact output (proposed option) | `n` pairs and `n` `owl:sameAs` | As above | As above |
| Expansion in place: add facts for every member at each derivation | As for rules | Each derivation copied `n^k` times for `k` positions | Ordinary |

The measurements in the tests decide between the first two: with `n` values of a
functional property, rules produce the following (release build, one machine with
other load; `cargo test --release --test owl_core explosion -- --ignored`):

| Equal values `n` | Facts, with equality rules | Time | Facts, without them |
| --- | --- | --- | --- |
| 100 | 20,439 | 0.33 s | 425 |
| 200 | 80,839 | 0.17 s | 825 |
| 400 | 321,639 | 0.77 s | 1,625 |
| 800 | 1,283,239 | 4.83 s | 3,225 |

The facts grow as `2n²`; with representatives the stored relation stays at about
`4n` (the facts without equality plus `n` class pairs), and only an expanded
output pays `n²`, as a stream. With the default output limit a run over a few
thousand equal terms ends with `LimitExceeded`, never with a partial closure.

### Join method for cyclic rules

None of the sixty flat clauses has a cyclic join: each is a tree of premises
joined on one variable at a time, for which the store's binary sorted joins are
measured above and in ADR 0016. Cyclic rules arrive with users' Datalog and with
SHACL. A triangle `(x p y), (y p z), (z p x)` over 400,000 edges measured
(`cargo test --release --lib cyclic -- --ignored`, one worker):

| Graph | Triangles | Binary pairs, time | Intersection steps, time | Store, binary |
| --- | --- | --- | --- | --- |
| uniform, 100,000 nodes | 39 | 1.6 M, 0.26 s | 2.4 M, 0.13 s | 0.43 s |
| uniform, 20,000 nodes | 7,857 | 8.0 M, 1.06 s | 15.2 M, 0.20 s | 1.25 s |
| skewed (hubs), 100,000 nodes | 179,208 | 646 M, 38.3 s | 778 M, 1.53 s | 180 s |
| skewed (hubs), 20,000 nodes | 1,234,359 | 456 M, 38.7 s | 830 M, 2.40 s | 101 s |

On skew a worst-case optimal join (sorted intersection one variable at a time) is
25 to 70 times faster than the binary plan. The store keeps binary joins for
acyclic rules and gets a leapfrog intersection over its sorted runs for rules
whose premise hypergraph is cyclic, chosen at compile time by the GYO reduction.

### 2. Rules driven by lists

A list-driven rule is compiled, per list in the data, into ordinary flat rules
before the strata run. `prp-spo2` with the chain `(p1 … pk)` becomes one rule of
`k` premises; `cls-int1` with `(c1 … ck)` one rule of `k` premises; `cls-uni`,
`cls-oo`, `prp-key`, `scm-int` and `scm-uni` become `k` rules each. The program form
already accepts any number of premises and constants anywhere, so no new join code
is needed. The rules depend on the data, so this is a stratum of its own: a first
pass reads the list structure (`rdf:first`, `rdf:rest`) of the schema, which is
small by the bound of ADR 0016 on rule descriptions; a list longer than the
configured bound, or a cyclic or branching list, is a typed refusal naming the
list, never a silent drop. Lists derived by rules (none are, in OWL 2 RL) would
need a fixpoint over the compilation; they are refused.

`cls-maxc2` and `cls-maxqc3/4` (cardinality 1) produce merges for section 1;
`cls-maxc1` and `cls-maxqc1/2` (cardinality 0) are inconsistency rules.

### 3. Inconsistency rules and the tolerant mode

Rules with head `false` compile to the existing `Relation::Diagnostic` of the
program form: their matches are findings with proofs, not facts. In strict mode a
finding ends the run with an inconsistency, as `Rdfs12Closure::run` does. The
tolerant mode of [ADR 0012](0012-datatype-errors.md) keeps all assertions and
reports each finding; for OWL it withholds nothing more, because none of these
rules derives facts, except merges: a merge that makes declared-different terms
equal is reported and **not made**, so the classes stay as before it. This is the
one place where tolerant output differs from the strict closure of a consistent
graph, and it is deterministic because merges are applied in order of their
smallest premise.

### 4. Negation, term creation and ordering for SHACL and SPARQL rules

The program form reserves these places (ADR 0016):

- **Stratified negation.** `datalog-structural-model` already stratifies; a
  negated premise compiles to an anti-join probe against the relation of a lower
  stratum, which is closed by then. The store's sorted runs answer it with the same
  batched probes as positive premises.
- **Term creation.** `Rule::creations` holds variables whose values are made after
  the premises match. A created term is the content hash of its rule and bound
  premises, so reruns, workers and spilling make the same term, and recursion
  through creation needs a bound on depth that the run limits enforce.
- **Ordering.** SHACL rule order and SPARQL rule order become strata: an ordered
  rule is in a stratum after the rules before it, closed to fixpoint in turn.

## W3C tests

The OWL 2 test cases (`owl2-test`, the approved cases of the OWL 2 test-case
repository) marked `profile: RL` and `semantics: RDF-Based`, positive and negative
entailment and consistency. Of these, the `rdfbased-sem-*` cases of the OWL 2
RDF-Based Semantics test suite cover each rule table: `rdfbased-sem-eqdis-*`
(equality and difference), `rdfbased-sem-prop-*` (property characteristics),
`rdfbased-sem-class-*` and `rdfbased-sem-restrict-*` (classes and restrictions),
`rdfbased-sem-key-*`, `rdfbased-sem-chain-*`, `rdfbased-sem-bool-*`,
`rdfbased-sem-enum-*`, `rdfbased-sem-npa-*` and `rdfbased-sem-ndis-*`. They would be
pinned by revision as the RDF 1.2 tests are, and counted per table; a case that
needs a part not yet implemented is reported as unsupported, not as a failure.

## Rule blocks and the default

The command selects rules as blocks that combine by union (`--rules`), each
declaring the blocks it needs. Without `--rules` it runs every block that is
complete and cannot grow quadratically: `rdfs` and `owl-relational` today.
`owl-equality` joins the default when section 1 is implemented; the list and
inconsistency blocks join when each is finished. `owl2-rl` stays refused until
every block of tables 4 to 9 exists, and then names all of them.

## Slices, in order

1. **Equality by representatives** (section 1) behind the block `owl-equality`,
   with the merge component, rewriting, expanded output and proofs; then the
   compact output option. Checked against the flat rules on the generated graphs
   of `tests/owl_core.rs`, which must agree exactly in expanded output.
2. **Inconsistency rules** (section 3) and the tolerant mode for them.
3. **List-driven rules** (section 2), with cardinality 0 and 1.
4. **The W3C OWL 2 RL RDF-based tests** pinned in the harness, and the name
   `owl2-rl` only when every part of tables 4 to 9 is present, datatypes included.
5. **Worst-case optimal joins for cyclic rules** (above), before user Datalog.
6. **Stratified negation and term creation**, then SHACL 1.2 rules and SPARQL rules
   translated to the form.

## Consequences

The flat blocks keep their names and their exact output; slice 1 changes how,
not what, they derive. Equality becomes code beside the rules, as datatypes are,
which keeps the rule form free of special cases. The output option of section 1 is
a new choice for users; the default keeps what OWL 2 RL entails.
