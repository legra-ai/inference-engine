---
title: OWL 2 RL rules about lists and contradictions
description: How the engine reads OWL lists, finds contradictions, and joins the facts for both.
permalink: /design/owl-rules/
parent: Design
nav_order: 13
grapharch:
  subject: urn:inference-engine:docs:owl-rules-design
---
# OWL 2 RL rules about lists and contradictions

Most rules of OWL 2 RL have a fixed number of premises and derive a fact, and run like any other rule
([ADR 0016](../adr/0016-one-rule-program-form.md)). This page is about the others: those that need a list, and those that
conclude that something is wrong. The rules that hold for them are in
[ADR 0017](../adr/0017-owl2-rl-beyond-the-relational-core.md). Those that make terms equal are in
[Equal terms and values](equality.md). The guide [OWL 2 RL](../owl2-rl.md#all-rules) has all rules and the block of each.

## Lists

The block `owl-lists` has the rules that derive facts from a list. The engine reads the
lists, and makes ordinary rules of them:

| Rule | For a list of `k` members |
| --- | --- |
| `prp-spo2` | one rule with `k` premises |
| `cls-int1` | one rule with `k` premises |
| `scm-int`, `scm-uni`, `cls-oo` | `k` facts, from the list alone |
| `cls-int2`, `cls-uni` | nothing: `scm-int` and `scm-uni` give a subclass for each member, and `cax-sco`, which the block needs, does the rest |

### What a rule keeps of its list

The rule for a list has the members as constants. The
triples of the list are not premises of a join. The fact that names the list, such as
`owl:intersectionOf`, is the first premise in each proof, and the clause of the catalog
for this length has the list as its other premises.

### When lists are read

At the start, and again if a round added a fact with `rdf:first`,
`rdf:rest` or a property that names a list, or if one of the names in the rules is equal to
another term now. No rule of OWL 2 RL about other things makes a list, but equal terms and
rules such as `prp-spo1` can. Then every rule about a list reads all facts once more.

### What is no list

A list has a member and a rest in each cell and ends in `rdf:nil`. If a
cell has none, or several that are not equal, or the list returns to one of its cells, then
nothing follows from any part of it. This is only known when no rule adds a fact any more,
so it is reported then, once for each fact that names such a list. The library calls
`ReasoningStore::malformed_list`. The engine reports a data quality finding of the kind
`MalformedList`, with the subject, the property and the start of the list. It is a violation, so
`check` fails: the data breaks the syntax of OWL, and conclusions can be missing. A run that infers
goes on without the list, and `--strict` makes it an error.

### Limits

A list for `scm-int`, `scm-uni` or `cls-oo` can have any length, as its cells are
read one after the other. The other rules need all members, and all lists together can have
1,048,576 of those in memory: beyond it the run ends with `Limit::ListMembers`. Rules take
far more memory than lists, so they are made and applied in batches of about 65,536
premises. A property chain has at most 32 properties, since each can multiply the matches
and needs buffers of its own; a longer one is not used, and is a finding
too, but only a warning of the kind `StatementWithoutEffect`, as nothing is wrong with it. A rule with
more than 16 premises reads all facts in each round. Otherwise a rule is applied once for
the new facts of each premise, which takes time with the square of their number. This does
not hold for the intersections that the store evaluates together.

### Many intersections together

The library makes a rule for each list. A store can take
over with `ReasoningStore::begin_lists`, and that of the command does so for `cls-int1`. It
reads the members of the smallest class of each list, or only the new members of each of its
classes if those are fewer. Each is a candidate. The candidates of many lists are sorted by
the next class of their list and by the thing, and compared with the sorted facts in one
forward pass. Those without such a fact are dropped, and the rest is sorted by the class
after that. A worker has at most 65,536 candidates at a time. Property chains stay rules of
their own, since they take little time. So does an intersection for a datatype of which the
run reviews the members, because a finding needs the premises. A store that wraps another
one must pass `begin_lists` on: without that the results are the same, but the run is slow.

### What lists take

Processor seconds and peak memory of a whole run with the other default rules:

| Data | Without | With `owl-lists` |
| --- | --- | --- |
| 100,000 intersections, 300,000 members in total | 2.2 s, 163 MiB | 3.6 s, 229 MiB |
| 2,000 lists of classes that have many members in common | 0.3 s, 46 MiB | 1.1 s, 97 MiB |
| 2,000 property chains, 400,000 facts | 0.8 s, 85 MiB | 1.6 s, 88 MiB |
| One enumeration of 500,000 individuals | 1.9 s, 181 MiB | 3.6 s, 222 MiB |
| 1M triples, irregular, no lists | 10.1 s, 959 MiB | 10.3 s, 953 MiB |

Medians of five runs with 8 workers, while other work ran on the same machine.

The runs with lists also finish in a container with 256 MiB and two cores, with and without
a disk for temporary files. The first takes 2.4 seconds there, and 10 seconds without the
passes above.

## Contradictions

Seventeen rules of OWL 2 RL conclude `false`. The block `owl-consistency` has the sixteen
that do not need the value spaces of datatypes:

| Rules | Where |
| --- | --- |
| `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-npa1`, `prp-npa2`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw`, `prp-adp`, `cax-adc` | `owl-consistency` |
| `eq-diff1` | `owl-equality`, while it makes terms equal. Without representatives, `owl-consistency` |
| `eq-diff2`, `eq-diff3` | `owl-consistency`. With `owl-equality` as well, that keeps such terms apart |
| `dt-not-type` | `rdfs`, as the finding `LiteralOutsideDatatype` of [ADR 0012](../adr/0012-datatype-errors.md) |

The shared catalog defines the rules. Their heads are relations of their own, so a match
cannot become a fact.

### Once, at the end

The rules derive nothing, so no other rule waits for them. They are
applied to the finished closure and not in each round. Every fact of a match is therefore
in the closure, and a contradiction among derived facts is found like any other.

### Nothing is withheld

A run without `--strict` reports each match and keeps all facts,
also the consequences of those that contradict each other. No rule says which of them is
wrong. Equality is different: terms that cannot be equal stay apart, as
[Equalities that cannot be](equality.md#equalities-that-cannot-be) describes. A strict run of the library ends at the first match. A strict run of the
command looks at all of them, prints the first in the order of the report, says whether
there are others, and exits with status 1. The message is then the same for any number of
workers.

### One finding for one contradiction

`cax-dw`, `prp-pdw`, `cls-com` and `prp-asyp` are
symmetric, so facts that state both directions match twice. The command reports one of the
two. With representatives, a class of equal terms has one name, and one finding where the
flat rules have one for each member.

### The number 0 is a value

The tables write `"0"^^xsd:nonNegativeInteger`. Data also has
`"0"^^xsd:integer` and `"00"^^xsd:nonNegativeInteger`, which are the same number. The
rules have a one-place relation for literals with that value, and the engine asks the
store, `ReasoningStore::cardinality`, about each literal that is the object of a maximum
cardinality. A store that cannot tell gives an error, not a run without the check.
`"0"^^xsd:double` is in another value space and is no cardinality, except with
`--numeric-identity exact-number`, where 0 is one number in every datatype.

### Joins of facts by the schema

`cax-dw`, `cls-com` and `prp-pdw` compare two facts about one thing by a
statement of the schema: a triangle, and thus a cyclic rule. The usual plan starts with
the schema and reads all members of a class for each class that is disjoint with it. For a
hundred classes that are disjoint with each other it reads each fact 99 times. If the plan
would read the facts more than eight times, the store starts with the facts in the order
of their subject. It keeps the pairs of the schema in memory, within the budget, so a
member with one of these types costs one look at each of its types. A member of more
classes than a class has partners is looked up by the partners. This is the intersection
of [the section on cyclic rules](#joins-of-cyclic-rules), for this one form of rule.

### Members of lists

`eq-diff2`, `eq-diff3`, `prp-adp` and `cax-adc` hold for each pair of
members of a list. A list of `n` classes has `n²/2` pairs, and a thing in `k` of them is in
`k²/2`. The store makes none of these pairs (`src/engine/store/pairs`). It sorts the facts about
the members of all lists by the list, by what they are about, and by the place of the member.
Two members that share something are then next to each other. So the time grows with the
facts about the members of each list, and the sort spills as any other does.

A thing in `k` members of one list is `k − 1` findings: for each member but the last, together
with the next one of the list. Each is a match of the rule, and nothing with a match is
without a finding. The other pairs follow from these.

A class that is twice in one list is disjoint with itself, so all its members are
findings. The same goes for two equal classes. It is what the rule says.

A list that is malformed is not used, and is a finding as [any other](#what-is-no-list). One without
the type that the rule asks for is nothing.

### Different terms and equality

With both blocks, the members of one `owl:AllDifferent`
stay apart as if `owl:differentFrom` were stated for each pair. A class of equal terms
remembers the lists that its members are in, and no two classes with the same list become
one. That is a row for each member and none for a pair. Without `owl-consistency` such a
list has no meaning, as the rules of `owl-equality` do not have it.

A term equals itself, and `1` has the value of `01`. So a list with one of them twice is a
contradiction, also in a graph where [nothing else can be equal](equality.md#when-nothing-can-be-equal). The
engine reasons without equality there, and such a list does not change that. It compares the members of the list with
each other, by name and by value, and does not read the rest of the graph for it. The work for equal terms would
take 13% more instructions for a million statements and one small list.

### What contradictions take

Processor seconds of a whole run, median of seven runs on a busy machine with 16 cores.
The other default rules are on in both columns:

| Data | Workers | Without | With `owl-consistency` |
| --- | --- | --- | --- |
| 1M triples, regular, no OWL constraints | 16 | 4.2 | 4.3 |
| 1M triples, irregular, no OWL constraints | 16 | 11.4 | 11.3 |
| 1M triples, regular, no OWL constraints | 1 | 3.9 | 3.9 |
| 1M triples, irregular, no OWL constraints | 1 | 10.6 | 10.7 |
| 1M triples, constraints on most of them | 16 | 2.1 | 3.1 |
| 1M triples, constraints on most of them | 1 | 1.7 | 2.7 |
| 900,000 members of 100 pairwise disjoint classes, one run | 16 | 2.0 | 2.8 |

Without the plan for [joins by the schema](#joins-of-facts-by-the-schema) the last run took 94 seconds. Peak memory differs by
less than the runs do.

For lists of terms that exclude each other:

Processor seconds of a whole run on 16 cores, median of three, on a busy machine:

| Data | Without these rules | With them |
| --- | --- | --- |
| 1M members of 100,000 classes, in 20,000 lists of 5 | 4.1 | 5.9 |
| 900,000 members of 100 classes in one list | 2.1 | 2.3 |
| 1M statements with 30 properties in one list | 1.8 | 2.0 |
| 100,000 names in one `owl:AllDifferent` | 1.0 | 4.7 |
| 200,000 members of 1,000 classes, each class in 100 lists | 1.0 | 9.2 |
| 1M triples without such lists | 4.9 | 5.0 |

The fourth reads one long list cell by cell, a few times. The fifth has 20 million facts
about a member of a list.

## Joins of cyclic rules

None of the sixty flat clauses has a cyclic join: each is a tree of premises
joined on one variable at a time, for which the store has binary sorted joins
([ADR 0016](../adr/0016-one-rule-program-form.md)). The rules of users can have cyclic joins, and so do some rules about
contradictions. A triangle `(x p y), (y p z), (z p x)` over 400,000 edges takes
(`cargo test --release --lib cyclic -- --ignored`, one worker):

| Graph | Triangles | Binary pairs, time | Intersection steps, time | Store, binary |
| --- | --- | --- | --- | --- |
| uniform, 100,000 nodes | 39 | 1.6 M, 0.26 s | 2.4 M, 0.13 s | 0.43 s |
| uniform, 20,000 nodes | 7,857 | 8.0 M, 1.06 s | 15.2 M, 0.20 s | 1.25 s |
| skewed (hubs), 100,000 nodes | 179,208 | 646 M, 38.3 s | 778 M, 1.53 s | 180 s |
| skewed (hubs), 20,000 nodes | 1,234,359 | 456 M, 38.7 s | 830 M, 2.40 s | 101 s |

On skew a worst-case optimal join (sorted intersection one variable at a time) is
25 to 70 times faster than the binary plan. That is why cyclic rules
are for an intersection and acyclic ones for binary joins. Whether the premise hypergraph of a rule is cyclic is known when
it is compiled, by the GYO reduction.

The store has such a plan for one form of rule: two facts about one thing that a third premise compares, as
[above](#joins-of-facts-by-the-schema). It takes this plan during the run, by the number of rows to read. All other rules,
cyclic ones too, have binary joins.

## The facts and datatypes that complete OWL 2 RL

`prp-ap`, `cls-thing`, `cls-nothing1` and `dt-type1` have no premises. Their facts are the start of the `scm-*` rules:
`scm-cls` needs `owl:Thing a owl:Class`. An ontology that states `owl:Thing a owl:Class` itself has that statement in the output,
but not, for example, `owl:Thing rdfs:subClassOf owl:Thing`, which follows from it in every graph.

Of `dt-type1`, a run states the datatypes that it interprets, and `rdfs:Literal`. With `--ignore-datatype xsd:date` it does not
say that `xsd:date` is a datatype.

A literal that is written with the datatype `rdf:PlainLiteral` has the language in its text: `"cat@en"^^rdf:PlainLiteral` is the
same value as `"cat"@en`, and `"cat@"^^rdf:PlainLiteral` is `"cat"`. All text is in this datatype, which would be one more fact for each text
of the input. So, like every datatype that nothing depends on, it has members only if the input or a rule names it, or with
`--include-axioms`.

## How it is verified

The tests run the approved W3C test cases with profile RL and the RDF-based semantics. The development dependency `owl2-conformance`
has the exact text of the W3C, with its license, and judges the answers. The library answers all checks, and the command some. The
checks that no rule can pass are in `tests/owl2_conformance_support/known-failures.toml`, with the reason. The test fails if another
check fails, if one that cannot pass starts to, or if there are more or fewer checks. [OWL 2 RL](../owl2-rl.md#w3c-test-cases) has the results.
