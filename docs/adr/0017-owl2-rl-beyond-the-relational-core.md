---
title: OWL 2 RL beyond the relational core
permalink: /architecture/owl2-rl-beyond-the-relational-core/
nav_order: 31
grapharch:
  subject: urn:inference-engine:docs:owl2-rl-beyond-the-relational-core
---
# ADR 0017: OWL 2 RL beyond the relational core

Status: Accepted for sections 1 to 3, which the command and the library implement: all rules of
OWL 2 RL are built. The other sections are proposed.

## Context

The blocks `rdfs-core`, `owl-relational` and `owl-equality` run the sixty positive flat clauses of
the shared catalogue through the one rule form of [ADR 0016](0016-one-rule-program-form.md).
By themselves they are not OWL 2 RL. Four parts of the rule set of the OWL 2 profiles specification
(tables 4 to 9) are not among them:

1. **Equality as rules is quadratic**, which section 1 solves. `eq-ref`, `eq-sym`, `eq-trans` and `eq-rep-*`
   derive, for a class of `n` equal terms, `n²` `owl:sameAs` facts and repeat every
   fact about one member `n` times in each position. The tests
   (`tests/owl_core.rs`, `equality_explosion`, added with the blocks) measure this.
2. **Rules driven by `rdf:List`**. Section 2 has the seven that derive other facts than
   equalities, section 1 `prp-key`, and section 3 the four that conclude `false`: `prp-spo2` (property chains),
   `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`, `scm-uni`, `prp-key`,
   `prp-adp`, `cax-adc`, `eq-diff2`, `eq-diff3`. Their premise count depends on the
   list length.
3. **Inconsistency rules**, which section 3 adds (`eq-diff1`, `prp-irp`, `prp-asyp`, `prp-pdw`,
   `prp-npa*`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1/2`, `cax-dw`,
   `dt-not-type`): their head is `false`.
   The rules for a maximum cardinality of 1, `cls-maxc2` and `cls-maxqc3/4`, need no
   list either. They make terms equal, so section 1 has them.
4. **Datatypes** (`dt-type*`, `dt-eq`, `dt-diff`): these stay dedicated code
   beside the rules, as for RDFS (ADR 0006, 0008).

SHACL 1.2 rules and SPARQL rules will be translated to the same rule form and need
negation, new terms and an order between rules.

## Decision

### 1. `owl:sameAs` through representatives

The command does not evaluate equality by rules. When the block `owl-equality` is
selected, a component beside the rules (`src/engine/store/equality`) keeps one
representative for each class of equal terms, over the immutable runs of ADR 0015.
The rules only ever read representatives.

**A step.** Before each round of the rules, the store works out what the facts
added since the last round make equal:

1. Every term of an added row gets the row that it equals itself (`eq-ref`).
2. Pairs of equal terms are collected in a sorted run: one for each added
   `owl:sameAs` row, and for each term with several values of a functional or
   inverse functional property a pair of the smallest value and each other one
   (`prp-fp`, `prp-ifp`). Restrictions to one value and keys do the same, as described
   below. These are never more pairs than rows. A property that is
   newly declared, or whose declaration has new terms, is read as a whole; for
   others only the terms with a new value are.
3. The pairs are joined to classes with a union-find of a limited size. Pairs that
   do not fit wait for the next pass, in which the terms so far are replaced by
   their representatives. `n` terms take about `2n / limit` passes over fewer and
   fewer pairs, whatever the shape of the classes, and the result does not depend on
   the limit.
4. Each run is read once for each table of renames that fits in memory. Rows with
   a renamed term leave their run. They come back, with representatives and without
   duplicates, as a new run.
5. The table of members and representatives is a sorted run as well.

The step repeats until no more terms are equal, because changed rows can hold
further equalities.

**Restrictions to one value** (`cls-maxc2`, `cls-maxqc3`, `cls-maxqc4`). For each
restriction whose maximum is a literal with the value 1, in whatever way it is written, the
values of each member are sorted by property, class of the value and member. Each further
value is paired with the smallest. Before that, values of a qualified restriction are
sorted by class, and those that are not in it are left out by reading the members of the
classes once.

**Keys** (`prp-key`). The members of the class are one group at first. Each property of the
key divides the groups by its values, and groups of one are left out. The members that
share a group after the last property are paired with the smallest. Every step is a sort. A
member without a value for one of the properties is equal to none, and neither the rule nor this asks that members have names, as `owl:hasKey`
in the direct semantics does. A key without properties makes nothing equal: the rule table
has no such rule, and read literally it would make all members one. A malformed list is
reported as in section 2 and not used. A key can have as many properties as a list can have
members in memory.

Members that share several values of a property are together in several groups after it. When
a key has more than four times as many rows as at the last check, two things keep that from going on:

1. **Groups with the same members.** One of them is enough: the others divide in the same way,
   and give the same pairs. A hash brings them together, and all their members are compared,
   so two groups with the same hash are never mixed up. This does not change any result.
2. **Couples.** If the key still has more than 65,536 rows, and also more than its members make
   couples, the couples are used instead. A couple stays for as long as its two members share a
   value of each property, and it is one row whatever number of values they share.

The first check compares with the rows after the first property, or with 4,096 if these are fewer. Each key is
looked at alone. So the change to couples depends on the facts, and not on the memory, the number
of workers, the order of the input or other keys.

A key with *n* members never keeps more rows than four times the largest of 65,536, the
number of facts with its first property, and *n*(*n* − 1)/2. Each property then takes at most a row for each of
these and each value of a member. That is polynomial, and all of it is sorted runs, which go to
disk, so the memory is limited. What stays slow is a key whose many members share several values
in ever different combinations: that takes time with the square of their number.
With 1,000 such members, 33 properties took 18 seconds of processor time, and 100 took 43. With `--max-memory 256`
the first of these used 90 MiB, and gave the same facts.
Without a limit, the engine uses up to half of the memory of the machine.

**With a contradiction**, a key that changes to couples can report other statements than groups would, and can
leave other terms equal, but each of them follows from the rules. Groups only compare a member with the
smallest one of its group. If those two are stated to be different, nothing compares the member with the others.
Couples compare any two members, so they are often left with more that is equal. In detail:

- Without a contradiction, groups and couples make the same terms equal.
- Both report something about the same classes of terms.
- If one such key takes part in a class of terms, and groups report a statement because of it, so do couples.
  Up to the first refused pair, both have the same terms equal: a pair that only couples have follows from two
  earlier ones with a smaller member.
- If several such keys take part, the contradiction is always reported, but perhaps because of another of them or of
  `owl:sameAs`. To find out which ones groups would report means to find one value of each property that two
  members share, and that no smaller member has all of. In the worst case that takes as long as the groups.

Two more things would leave out rows, but would change what is reported for keys with few groups, so they are not done.
A group within a larger one adds no equality, but with a contradiction its pairs decide which statements are reported.
The pairs of a group whose members are equal for another reason count in the notice below.

A store that has no representatives gets a rule for each key. There every shared value is a
match of its own, so such a key keeps the limit of 32 properties.

A later step only looks at members that are new or have a new value. For a key it adds
everyone who shares a value of the first property with one of these, since nobody else can
have the same key. All members are read again if a restriction or key is new, or if a term
came into the class of the values. Members and values are both read in ascending order, so
this takes one pass over the property.

The notice of names that were combined shows a key by its properties, of which a key with more
than 32 shows five, and a restriction by
the property that it is about. Neither shows a value. A shared value can be
written in several ways, such as `1` and `01` ([ADR 0021](0021-equal-literal-values.md)).

**Semi-naive evaluation stays right** because a changed row is a new row in a new
run. A rule reads it as added, so each join that the change makes possible is
found in the next round. Rows that did not change keep their age, and what they
derive together was derived before.

**The names in the rules** can be equal to other terms too. Rules, and the
component itself, read the representative of each constant. If a step changes one of
these, the next round reads every fact as new, since the rule now means something
else. RDF, RDFS and datatype names, and `rdf:_n`, are looked for outside the
rules as well, by the closure of ADR 0009. They always represent their class, so two
of them, or one and a literal with a recognized datatype, cannot be equal. That is a
contradiction like those below.

**The choice of the representative** is internal and never shown: a name of RDF
first, then a literal of a recognized datatype, a triple term, and otherwise the
term with the smallest identifier. Identifiers follow the first occurrence in the
input, so they do not depend on workers, memory or spilling, but they do depend on
the order of the input. The linked and compact outputs, which do show a choice, make
their own.

**Linked output**, the default. It is the input as it was written, together with the
compact output below: all facts under one name of each class, and a link to that name
from each other member. No row is written twice, so it has at most the rows of the
compact output and those of the input that use another name. Assertions are written
while they are read. The other rows of a graph come after its last round, as a later merge
can change their name. `--emit asserted` is the input; `--emit inferred` is everything
else, so a fact that the input states about another member is there under the
chosen name. Graphs have their own classes, and so their own names. A term that nothing
else equals has the rows it has without `owl-equality`, and none that it equals itself.

**When nothing can be equal**, the default does not run any of this. The input is
read before the first round. If the terms `owl:sameAs`, `owl:differentFrom`,
`owl:FunctionalProperty`, `owl:InverseFunctionalProperty`, `owl:maxCardinality`,
`owl:maxQualifiedCardinality` and `owl:hasKey` do not occur in it, the
run uses the plan without `owl-equality`, unless a rule can tell literals with one value
apart and there are some ([ADR 0021](0021-equal-literal-values.md)). This is exact. Two
other terms only become equal through a row with the predicate `owl:sameAs`, with a property of one of the two
types, or with one of the last three as the predicate of a restriction or key. A conclusion of a rule has only names that are in the rule or in its
premises. The rules with one of these names in the conclusion are `eq-ref`, which
makes a term equal to itself, and `eq-sym`, `eq-trans`, `prp-fp`, `prp-ifp`, `cls-maxc2`,
`cls-maxqc3`, `cls-maxqc4` and `prp-key`, whose premises have one of the names too. So no first row between two different terms can
exist. Only the linked form does this: the others also say of terms that they equal
themselves, or have to be chosen.

**Expanded output** (`--same-as expanded`). Each row over representatives stands for the rows with every
combination of members, which is what OWL 2 RL entails. They are not stored. After the
last round each worker reads some rows, makes the combinations a batch at a time,
sorts the batch, leaves out the rows of the input, and writes the others. Assertions are
written while they are read, as in other runs. Inferred rows of a graph come after
its last round. A graph with a class of `n` terms still has `n²` equalities in the
output; only writing them takes that long. `--max-inferred` counts rows as they are
written: beyond it the run ends with an error and status 1, and stdout then has every
assertion and an arbitrary part of the inferred rows. There is no limit by
default. `--buffer-output` keeps such a part back.

**Compact output** (`--same-as compact`). Each fact is written once, for one name of
each class, and each other member gets one fact that it is `owl:sameAs` that name. A
literal or triple term cannot be a subject, so for these the name is the subject.
The name is a term of RDF, RDFS, OWL or XSD if there is one, then an IRI, then a blank
node, and among these the first by its text. It does not depend on the order of the
input, though labels of blank nodes depend on the order of the files. A class of only
literals and triple terms has no name; its facts are written with one of the literals, and
those of the input as they were ([ADR 0021](0021-equal-literal-values.md)). That a
term equals itself is left out unless the input says so. With OWL 2 RL, the
expanded output follows from the compact one: nothing is lost. A fact of the input
about another member is written for the name, so
assertions are not written before the last round, and `--emit inferred` leaves out
the facts that the input has in the same words. An equality of the input that cannot
be is written as it was.

**Equalities that cannot be.** Two terms are not made equal if a fact states that
members of their classes are different (`eq-diff1`), if both classes have a member of
one `owl:AllDifferent` (`eq-diff2`, `eq-diff3`), or if both have a
literal of a recognized datatype and these are not known to have the same value.
Values are compared as `--numeric-identity` says. By default that is as XSD defines them,
across datatypes: `"1"^^xsd:integer`,
`"01"^^xsd:integer` and `"1.0"^^xsd:decimal` can be equal, `"1"^^xsd:double` cannot be
equal to them. An ill-typed or unchecked literal has no known value, and is equal
to no other literal with a recognized datatype. Literals with other datatypes have values that
nobody here knows; they become equal like other terms. A class
of terms has a value if its representative is a literal, so nothing else has to be
remembered between steps.

A strict run prints the first such equality and fails. A tolerant one records a
finding, does not make the terms equal, and leaves the `owl:sameAs` fact out of
what the rules read; if it was asserted, it stays in the output. The classes
without a contradiction are not affected. In the others the pairs are taken one by
one, in the order of the identifiers of their terms, so the result is the same with any
number of workers. It can differ if the input comes in another order. This is
done in memory for one class at a time. If the terms of a contradicting class do not
fit, none of them are made equal, and the run reports that once. Leaving out
equalities is sound, but this one depends on `--max-memory`, which is why the message
asks for more. At least 57,344 terms fit, and
458,752 in a container with 256 MiB.

If a difference only follows later, from terms that are equal already, then the finding
is reported and the terms stay equal: facts that were derived from it cannot be
told from others.

**A notice about names that a property made equal.** A vocabulary can say that a mailbox
is unique, and then two people who share one become one person. That is what the standard
says, and a surprise. So a run ends with a line on stderr for each of the five properties
that made the most names equal, with how many names, and with the number of further
properties. The line never has the shared value, which can be personal.

- A pair counts if the facts `owl:sameAs` of the step do not make the two equal
  themselves. Names that they do make equal count as one, so the number does not depend on
  the choice of pairs. Pairs that were refused, and pairs of literals, do not count.
- The names of each property are sorted runs, like the classes. A step in which no
  property gives a pair does none of this.
- It is not in the quality report. The names follow from the facts and nothing is wrong
  with them. In SHACL a result of any severity, also `sh:Info`, makes `sh:conforms` false,
  and the kinds of the Data Quality Ontology are issues. The provenance already has the
  rules and the inputs, which give the same names again. So the notice is on stderr only,
  `--quiet` leaves it out, and no exit status depends on it.

**Literals.** Two literals of the input with the same value are equal by `dt-eq`, which is
one more source of pairs. [ADR 0021](0021-equal-literal-values.md) has this, and why no
output has the facts of `dt-diff`.

**Proofs.** The command keeps none. The library has them, and works on any store that
can remember one link for each term (`RepresentativeStore`,
`Reasoner::run_with_representatives`). It never replaces a fact. It states the same
fact about representatives as well, by `eq-rep-*` from the fact that the old name
equals the new one. When two classes merge, that fact follows from the one that makes
them equal by `eq-sym` and `eq-trans`, along the links of the two terms. So each fact is
the conclusion of a rule of the catalogue from facts that were there before. Only that two
literals have one value has evidence of its own, which names both. `n` equal terms take a number of facts in
proportion to `n`. `Reasoner::state_member_fact` states any other fact that follows,
with the chain that proves it. Names in the rules always represent their class; if two
of them are equal, or one and a literal with a value, the run ends with a typed error.
This run is strict. Facts about replaced names stay, and rules read them, so it also
derives what follows without equality. `Reasoner::run` still applies the ten rules.

**Alternatives.**

| Approach | Stored for a class of `n` | Output |
| --- | --- | --- |
| Rules | `n²` `owl:sameAs` plus `n` copies of each fact per position | the same facts |
| Representatives, linked output | `n` pairs, and each fact once | the input, each fact once, and `n` `owl:sameAs` |
| Representatives, expanded output | as above | the same facts as the rules |
| Representatives, compact output | as above | each fact once, and `n` `owl:sameAs` |

With the rules, `n` values of a functional property took (release build):

| Equal values `n` | Facts, with equality rules | Time | Facts, without them |
| --- | --- | --- | --- |
| 100 | 20,439 | 0.33 s | 425 |
| 200 | 80,839 | 0.17 s | 825 |
| 400 | 321,639 | 0.77 s | 1,625 |
| 800 | 1,283,239 | 4.83 s | 3,225 |

On all cores of a workstation, and with `n` terms of the input equal in classes of
different sizes, representatives take (`owl-equality` alone, but for the first, which
adds `rdfs,owl-relational`):

| Input | Statements | Expanded output | Time | Compact output | Time |
| --- | --- | --- | --- | --- | --- |
| 100,000 classes of 2 to 5, with types, names and links | 1,648,235 | 14,462,036 | 2.7 s | 1,964,947 | 1.9 s |
| 3 million classes of 2 | 3,000,000 | 12,000,000 | 4.3 s | 3,000,000 | 3.7 s |
| 200,000 mailboxes with 2 to 5 owners, an inverse functional property | 1.4 million | 6,290,000 | 1.1 s | 1,399,185 | 0.8 s |
| One class of 3,000, the values of a functional property | 3,001 | 9.0 million | 1.4 s | 3,001 | 0.01 s |
| One class of 3 million, in a chain | 3,000,000 | 9 × 10¹² | not feasible | 3,000,000 | 2.9 s |

The linked output, with all default rules and processor time, against the same rules
without `owl-equality`:

| Input | Without | Linked | Compact | Expanded |
| --- | --- | --- | --- | --- |
| 1 million regular statements, no equality vocabulary | 4.17 million, 4.26 s | the same, 4.21 s | | |
| 1 million varied statements, no equality vocabulary | 5.21 million, 11.12 s | the same, 11.00 s | | |
| The latter, and a functional property that is not used | 5.21 million, 10.6 s | the same, 11.5 s | the same, 11.1 s | 5.38 million, 11.4 s |
| The latter, and 1% of its terms in classes of 2 to 5 | 5.21 million, 10.9 s | 5.25 million, 11.8 s | 5.19 million, 11.7 s | 5.71 million, 12.4 s |
| 100,000 classes of 2 to 5, as above | 3.20 million, 3.7 s | 3.19 million, 4.7 s | 1.96 million, 4.2 s | 14.46 million, 8.9 s |

In the first table, the flat rules took 6.3 s and 2.2 GB of memory for the first input;
representatives took 0.3 GB.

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

The block `owl-lists` has the rules that derive facts from a list. The engine reads the
lists, and makes ordinary rules of them:

| Rule | For a list of `k` members |
| --- | --- |
| `prp-spo2` | one rule with `k` premises |
| `cls-int1` | one rule with `k` premises |
| `scm-int`, `scm-uni`, `cls-oo` | `k` facts, from the list alone |
| `cls-int2`, `cls-uni` | nothing: `scm-int` and `scm-uni` give a subclass for each member, and `cax-sco`, which the block needs, does the rest |

**What a rule keeps of its list.** The rule for a list has the members as constants. The
triples of the list are not premises of a join. The fact that names the list, such as
`owl:intersectionOf`, is the first premise in each proof, and the clause of the catalogue
for this length has the list as its other premises.

**When lists are read.** At the start, and again if a round added a fact with `rdf:first`,
`rdf:rest` or a property that names a list, or if one of the names in the rules is equal to
another term now. No rule of OWL 2 RL about other things makes a list, but equal terms and
rules such as `prp-spo1` can. Then every rule about a list reads all facts once more.

**What is no list.** A list has a member and a rest in each cell and ends in `rdf:nil`. If a
cell has none, or several that are not equal, or the list returns to one of its cells, then
nothing follows from any part of it. This is only known when no rule adds a fact any more,
so it is reported then, once for each fact that names such a list. The library calls
`ReasoningStore::malformed_list`. The engine reports a data quality finding of the kind
`MalformedList`, with the subject, the property and the start of the list. It is a violation, so
`check` fails: the data breaks the syntax of OWL, and conclusions can be missing. A run that infers
goes on without the list, and `--strict` makes it an error.

**Limits.** A list for `scm-int`, `scm-uni` or `cls-oo` can have any length, as its cells are
read one after the other. The other rules need all members, and all lists together can have
1,048,576 of those in memory: beyond it the run ends with `Limit::ListMembers`. Rules take
far more memory than lists, so they are made and applied in batches of about 65,536
premises. A property chain has at most 32 properties, since each can multiply the matches
and needs buffers of its own; a longer one is not used, and is a finding
too, but only a warning of the kind `StatementWithoutEffect`, as nothing is wrong with it. A rule with
more than 16 premises reads all facts in each round. Otherwise a rule is applied once for
the new facts of each premise, which takes time with the square of their number. This does
not hold for the intersections that the store evaluates together.

**Many intersections together.** The library makes a rule for each list. A store can take
over with `ReasoningStore::begin_lists`, and that of the command does so for `cls-int1`. It
reads the members of the smallest class of each list, or only the new members of each of its
classes if those are fewer. Each is a candidate. The candidates of many lists are sorted by
the next class of their list and by the thing, and compared with the sorted facts in one
forward pass. Those without such a fact are dropped, and the rest is sorted by the class
after that. A worker has at most 65,536 candidates at a time. Property chains stay rules of
their own, since they take little time. So does an intersection for a datatype of which the
run reviews the members, because a finding needs the premises. A store that wraps another
one must pass `begin_lists` on: without that the results are the same, but the run is slow.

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

**Keys and cardinality 1.** `prp-key`, `cls-maxc2` and `cls-maxqc3/4` make terms equal, so
the block `owl-equality` has them (section 1). `cls-maxc1` and `cls-maxqc1/2` (cardinality 0) are inconsistency
rules.

### 3. Inconsistency rules and the tolerant mode

Seventeen rules of OWL 2 RL conclude `false`. The block `owl-consistency` has the sixteen
that do not need the value spaces of datatypes:

| Rules | Where |
| --- | --- |
| `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-npa1`, `prp-npa2`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw`, `prp-adp`, `cax-adc` | `owl-consistency` |
| `eq-diff1` | `owl-equality`, while it makes terms equal. Without representatives, `owl-consistency` |
| `eq-diff2`, `eq-diff3` | `owl-consistency`. With `owl-equality` as well, that keeps such terms apart |
| `dt-not-type` | `rdfs`, as the finding `LiteralOutsideDatatype` of [ADR 0012](0012-datatype-errors.md) |

The shared catalogue defines the rules. Their heads are relations of their own, so a match
cannot become a fact.

**Once, at the end.** The rules derive nothing, so no other rule waits for them. They are
applied to the finished closure and not in each round. Every fact of a match is therefore
in the closure, and a contradiction among derived facts is found like any other.

**Nothing is withheld.** A run without `--strict` reports each match and keeps all facts,
also the consequences of those that contradict each other. No rule says which of them is
wrong. Equality is different: terms that cannot be equal stay apart, as section 1
describes. A strict run of the library ends at the first match. A strict run of the
command looks at all of them, prints the first in the order of the report, says whether
there are others, and exits with status 1. The message is then the same for any number of
workers.

**One finding for one contradiction.** `cax-dw`, `prp-pdw`, `cls-com` and `prp-asyp` are
symmetric, so facts that state both directions match twice. The command reports one of the
two. With representatives, a class of equal terms has one name, and one finding where the
flat rules have one for each member.

**The number 0 is a value.** The tables write `"0"^^xsd:nonNegativeInteger`. Data also has
`"0"^^xsd:integer` and `"00"^^xsd:nonNegativeInteger`, which are the same number. The
rules have a one-place relation for literals with that value, and the engine asks the
store, `ReasoningStore::cardinality`, about each literal that is the object of a maximum
cardinality. A store that cannot tell gives an error, not a run without the check.
`"0"^^xsd:double` is in another value space and is no cardinality.

**Joins.** `cax-dw`, `cls-com` and `prp-pdw` compare two facts about one thing by a
statement of the schema: a triangle, and thus a cyclic rule. The usual plan starts with
the schema and reads all members of a class for each class that is disjoint with it. For a
hundred classes that are disjoint with each other it reads each fact 99 times. If the plan
would read the facts more than eight times, the store starts with the facts in the order
of their subject. It keeps the pairs of the schema in memory, within the budget, so a
member with one of these types costs one look at each of its types. A member of more
classes than a class has partners is looked up by the partners. This is the intersection
of the section on cyclic rules above, for this one form of rule.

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

Without the plan of the last paragraph the last run took 94 seconds. Peak memory differs by
less than the runs do.


**Members of lists.** `eq-diff2`, `eq-diff3`, `prp-adp` and `cax-adc` hold for each pair of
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

A list that is malformed is not used, and is a finding as in section 2. One without
the type that the rule asks for is nothing.

**Different terms and equality.** With both blocks, the members of one `owl:AllDifferent`
stay apart as if `owl:differentFrom` were stated for each pair. A class of equal terms
remembers the lists that its members are in, and no two classes with the same list become
one. That is a row for each member and none for a pair. Without `owl-consistency` such a
list has no meaning, as the rules of `owl-equality` do not have it.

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

The approved OWL 2 test cases of the W3C with profile RL and the RDF-based semantics are pinned
in the tests: 68 cases with 98 checks of consistency, inconsistency and entailment.
[ADR 0022](0022-the-name-owl2-rl.md) has how they are stored and what a failure means, and
[OWL 2 RL](../owl2-rl.md#w3c-test-cases) has the results.

## Rule blocks and the default

The command selects rules as blocks that combine by union (`--rules`), each
declaring the blocks it needs. Without `--rules` it runs every block that is
complete and cannot grow quadratically: `rdfs`, `owl-relational`, `owl-equality`,
`owl-consistency` and `owl-lists` today. With representatives and the linked output neither
the reasoning nor the output of `owl-equality` grows with the square of a class.
`owl-consistency` adds no fact and withholds none, so only the report and the time of a run
change. `owl-lists` takes hardly any time on data without lists. A property chain can
derive many facts, as a transitive property in `owl-relational` can. `owl2-rl`
is a name for these five, which have every rule of tables 4 to 9.
[ADR 0022](0022-the-name-owl2-rl.md) says when a run may have that name.

## Slices, in order

1. **Equality by representatives** (section 1) behind the block `owl-equality`:
   built, with three outputs in the command and with proofs in the library. All agree
   exactly with the flat rules and with a naive evaluation of them on generated
   graphs.
2. **Inconsistency rules** (section 3) behind the block `owl-consistency`, with the
   tolerant mode for them: built.
3. **List-driven rules** (section 2) behind the block `owl-lists`: chains, intersections,
   unions and enumerations are built. Keys and cardinality 1, which make terms equal, are
   built in the block `owl-equality`, and the four that conclude `false` in `owl-consistency`.
4. **The W3C OWL 2 RL RDF-based tests** pinned in the tests, and the name `owl2-rl` now that
   every part of tables 4 to 9 is present, datatypes included: built, see
   [ADR 0022](0022-the-name-owl2-rl.md).
5. **Worst-case optimal joins for cyclic rules** (above), before user Datalog.
6. **Stratified negation and term creation**, then SHACL 1.2 rules and SPARQL rules
   translated to the form.

## Consequences

The flat blocks keep their names. For a graph without contradictions
`owl-equality` has the output of its rules; slice 1 changes how, not what, it
derives. Equality becomes code beside the rules, as datatypes are,
which keeps the rule form free of special cases. The default output leaves to its
reader what the links say, so a query has to follow them. Data that calls a property
functional and gives it two different values has findings by default, and so does data
with a member of two disjoint classes.
