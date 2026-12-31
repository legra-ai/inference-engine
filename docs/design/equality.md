---
title: Equal terms and values
description: How the engine finds equal terms, keeps one representative for each class, and writes the result.
permalink: /design/equality/
parent: Design
nav_order: 12
grapharch:
  subject: urn:inference-engine:docs:equality-design
---
# Equal terms and values

This page explains how the block `owl-equality` works inside. The rules that it has to follow are in
[ADR 0017](../adr/0017-owl2-rl-beyond-the-relational-core.md) for equal terms and in
[ADR 0021](../adr/0021-equal-literal-values.md) for equal values. [Equal terms](../equal-terms.md) shows with
examples what comes out.

`eq-ref`, `eq-sym`, `eq-trans` and `eq-rep-*` derive, for a class of `n` equal terms, `n²` `owl:sameAs` facts and repeat
every fact about one member `n` times in each position. So a component beside the rules (`src/engine/store/equality`) keeps
one representative for each class of equal terms, over the immutable runs of [ADR 0015](../adr/0015-sorted-column-runs.md).
The rules only ever read representatives.

## A step

Before each round of the rules, the store works out what the facts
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

## Restrictions to one value

These are the rules `cls-maxc2`, `cls-maxqc3` and `cls-maxqc4`. For each
restriction whose maximum is a literal with the value 1, in whatever way it is written, the
values of each member are sorted by property, class of the value and member. Each further
value is paired with the smallest. Before that, values of a qualified restriction are
sorted by class, and those that are not in it are left out by reading the members of the
classes once.

## Keys

This is the rule `prp-key`. The members of the class are one group at first. Each property of the
key divides the groups by its values, and groups of one are left out. The members that
share a group after the last property are paired with the smallest. Every step is a sort. A
member without a value for one of the properties is equal to none, and neither the rule nor this asks that members have names, as `owl:hasKey`
in the direct semantics does. A key without properties makes nothing equal: the rule table
has no such rule, and read literally it would make all members one. A malformed list is
reported [like any other](owl-rules.md#what-is-no-list) and not used. A key can have as many properties as a list can have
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

### Keys and contradictions

With a contradiction, a key that changes to couples can report other statements than groups would, and can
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

Two more things would leave out rows, but would change what is reported for keys with few groups, so the engine does neither.
A group within a larger one adds no equality, but with a contradiction its pairs decide which statements are reported.
The pairs of a group whose members are equal for another reason count in the [notice](#the-notice-about-names-that-a-property-made-equal).

A store that has no representatives gets a rule for each key. There every shared value is a
match of its own, so such a key keeps the limit of 32 properties.

## Later steps

A later step only looks at members that are new or have a new value. For a key it adds
everyone who shares a value of the first property with one of these, since nobody else can
have the same key. All members are read again if a restriction or key is new, or if a term
came into the class of the values. Members and values are both read in ascending order, so
this takes one pass over the property.

## Why semi-naive evaluation stays right

A changed row is a new row in a new
run. A rule reads it as added, so each join that the change makes possible is
found in the next round. Rows that did not change keep their age, and what they
derive together was derived before.

## The names in the rules

The names in the rules can be equal to other terms too. Rules, and the
component itself, read the representative of each constant. If a step changes one of
these, the next round reads every fact as new, since the rule now means something
else. RDF, RDFS and datatype names, and `rdf:_n`, are looked for outside the
rules as well, by the closure of [ADR 0009](../adr/0009-rdfs-closure.md). They always represent their class, so two
of them, or one and a literal with a recognized datatype, cannot be equal. That is a
contradiction like [those below](#equalities-that-cannot-be).

## The choice of the representative

The choice is internal and never shown: a name of RDF
first, then a literal of a recognized datatype, a triple term, and otherwise the
term with the smallest identifier. Identifiers follow the first occurrence in the
input, so they do not depend on workers, memory or spilling, but they do depend on
the order of the input. The linked and compact outputs, which do show a choice, make
their own.

A literal gets its datatypes by its value, before the rules run. A literal that only the condition of a rule
names is not in the graph and gets none, but it can come to stand for one that is. Its typings then arrive during the
run. So whether a typing is an error depends on the value, whatever spelling stands for it: `1.0` is an integer,
and `1.5` is not. A strict run and one that reports findings decide this in the same way.

## Output

[Equal terms](../equal-terms.md#three-forms-of-output) has the three forms and how to choose.

**Linked output** is the input as it was written, together with the
compact output below: all facts under one name of each class, and a link to that name
from each other member. No row is written twice, so it has at most the rows of the
compact output and those of the input that use another name. Assertions are written
while they are read. The other rows of a graph come after its last round, as a later merge
can change their name. `--emit asserted` is the input; `--emit inferred` is everything
else, so a fact that the input states about another member is there under the
chosen name. Graphs have their own classes, and so their own names. A term that nothing
else equals has the rows it has without `owl-equality`, and none that it equals itself.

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
those of the input as they were ([Spellings in the output](#spellings-in-the-output)). That a
term equals itself is left out unless the input says so. With OWL 2 RL, the
expanded output follows from the compact one: nothing is lost. A fact of the input
about another member is written for the name, so
assertions are not written before the last round, and `--emit inferred` leaves out
the facts that the input has in the same words. An equality of the input that cannot
be is written as it was.

## When nothing can be equal

The default form then does not run any of this. The input is
read before the first round. If the terms `owl:sameAs`, `owl:differentFrom`,
`owl:FunctionalProperty`, `owl:InverseFunctionalProperty`, `owl:maxCardinality`,
`owl:maxQualifiedCardinality` and `owl:hasKey` do not occur in it, the
run uses the plan without `owl-equality`, unless a rule can tell literals with one value
apart and there are some ([Only if a rule can tell](#only-if-a-rule-can-tell)). This is exact. Two
other terms only become equal through a row with the predicate `owl:sameAs`, with a property of one of the two
types, or with one of the last three as the predicate of a restriction or key. A conclusion of a rule has only names that are in the rule or in its
premises. The rules with one of these names in the conclusion are `eq-ref`, which
makes a term equal to itself, and `eq-sym`, `eq-trans`, `prp-fp`, `prp-ifp`, `cls-maxc2`,
`cls-maxqc3`, `cls-maxqc4` and `prp-key`, whose premises have one of the names too. So no first row between two different terms can
exist. Rule files can tell any two terms apart, and the names in them count as names of the input.
The lists of [different terms](owl-rules.md#different-terms-and-equality) that have one term twice are found without this work.

Only the linked form does this: the others also say of terms that they equal
themselves, or have to be chosen.

## Equalities that cannot be

Two terms are not made equal if a fact states that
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

## The notice about names that a property made equal

A vocabulary can say that a mailbox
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

The notice of names that were combined shows a key by its properties, of which a key with more
than 32 shows five, and a restriction by
the property that it is about. Neither shows a value. A shared value can be
written in several ways, such as `1` and `01` ([Equal values](#equal-values)).

## Equal values

`dt-eq` makes literals with the same value equal. That is one more source of pairs for [a step](#a-step).

Which numbers are the same depends on the numeric identity policy, of which [Equal
terms](../equal-terms.md#which-numbers-are-the-same) has the table. `0.1` as `xsd:decimal`, `xsd:float` and `xsd:double` are
three numbers under every policy, since the last two are rounded. `0.0` and `-0.0` of `xsd:double` are one number for
`ExactNumber` only. The check that two literals cannot be equal uses the policy too.

**Other values** do not depend on the policy. They have the value identity of XSD 1.1 and
RDF 1.2, as `rdf_reasoning::RdfSelectedValue` has it:

- `12:00:00Z` and `13:00:00+01:00` are the same moment, but not the same value.
- An ill-typed literal, one that was too large to look at, and one with a datatype that is
  not in the map, have no known value. Each equals only itself.

### How literals are compared

Named rules make no new literals, so the classes are worked out once, after loading and
before the first round. The literals of recognized datatypes are sorted by a stable hash of
their value, and those with the same hash are compared by value. A hash only brings
candidates together; it never decides. This is one more source of pairs for the
step. Numbers of the decimal value space are hashed by their digits, without zeros that make
no difference, so most literals are never interpreted. Text is only looked at if the input
has text of two datatypes, as it is its own value.

A literal that a rule file or a shape calculates is looked up by its value among the literals of its graph: see [Values and new
terms](sparql-rl.md#values-and-new-terms).

**Datatypes of an exact number.** With `ExactNumber` one value can be in the datatypes of
several value spaces. RDFS typing then puts each spelling in the datatypes of all of them.
Otherwise the literal that represents the others would be in a datatype that does not have it,
and `check` would report a contradiction that is not there.

### Only if a rule can tell

Equal values change a result only where a rule meets one
literal twice: a variable that is the object of two premises, or an object that the data
gives to a rule, as `owl:hasValue` does. A rule that copies an object into another fact
can tell as well, since the input can have that fact with another spelling, which must then
not be repeated ([below](#spellings-in-the-output)). An example is `rdfs:subPropertyOf`. Which rules those are follows
from their definitions (`RuleSelection::value_rules`). If the terms that these rules read do not
occur in the input, nothing is sorted. Otherwise a run without two spellings of one value
pays for the sort and nothing else. The `expanded` output has every spelling, so for that
form the literals are always sorted.

**Shapes can tell too, if they see inferred facts** ([ADR 0025](../adr/0025-shacl-validation.md)): `sh:hasValue 5` asks for a
value, and `sh:maxCount 1` counts them. So the literals are also sorted for a run with `--shapes-on inferred`, and
a report does not depend on the form of the output or on other rules of the run. A value that only the
shapes name is looked up among the literals of each graph. It does not become one of them, so the facts are the
same with and without shapes. Shapes on stated facts compare terms, as SHACL says. A query in a shape is treated
in the same way, also for values that it calculates. One case is left out: a text with a datatype such as `xsd:token`
that only a calculation makes does not find the string in the data, since every text would have to be compared for that.

A report shows the spelling that inferred facts have ([below](#spellings-in-the-output)), also in its messages. The literal that stands for the
others within the engine is the one that was read first, so it would depend on the order of the input.

### Why `dt-diff` has no facts

`n` literals with different values have `n²` facts `owl:differentFrom`. Every use of such a
fact is there already: the values of a literal decide whether it can be equal to another
one. So no output form writes them, also not `expanded`. This is
for literals of every datatype. Two IRIs can be different names for one thing, so there
`owl:differentFrom` does say something. No other rule derives it. The input can have it,
also for literals of unknown datatypes, and it is kept and checked.

### Spellings in the output

**A fact is not repeated for another spelling of its value.** By the rules, `:h :age 9`
and an unrelated `"09"^^xsd:integer` entail `:h :age 09` as well. This adds no information,
and a file with prices as `1.5` and `1.50` would come back with both for each of them.

| Output | What it has |
| --- | --- |
| `linked`, `compact` | A fact of the input keeps its spelling. An inferred fact has one spelling: of those in the graph, the first by its text |
| `expanded` | Every spelling that occurs in the graph, which is what OWL 2 RL entails |

The same holds for literals that another fact makes equal. So `linked` and `compact`
do not have such a fact once for each spelling.

**A spelling that a rule or shape only asks for is not one of the graph.** With `:a :q 1`, a
condition with `01` finds the fact, and stays the only place with `01`. A rule that writes `01`
in a conclusion does add it, once the rule was applied, and so does a calculation whose value
the graph did not have. The rules take all of these as one term, so the graph remembers which
of the literals that rules name it has (`Asked`). That takes no pass over the facts: the
literals are looked up when they are made equal.

A conclusion that is gone in the end adds no spelling: a temporary or expected fact, or one
that a later fact made wrong. So a draft of a graph keeps its conclusions with the literals
that their rules name (`Drafted`), and the graph gets those of the conclusions that stay.

**Findings have the spelling that facts have**, also about facts of the input: with `1` and
`1.0` in the input, a finding about the fact with `1.0` says `1`. Only a finding about terms
that would be equal keeps both, as it can be about two spellings. The message of a strict run
comes before the graph is complete, so it has the first spelling, by its text, that the graph
had before the rules.

If a name equals a value, `linked` has a link from the name to one spelling. `compact` writes
the name in place of the value, so it has a link to each spelling. The others would otherwise be
lost, and `expanded` would not follow from it. These links are the only inferred facts there
that differ in nothing but a spelling.

Two facts of the input that differ only in the spelling stay two facts, in all forms. The
run does not decide which one the author meant.

A line on stderr counts the values of the input that are written in several ways, after the line about
combined names, and `--quiet` leaves it out. What rules calculate does not count. The line is no finding: the data is not wrong.

## Proofs

The command keeps none. The library has them, and works on any store that
can remember one link for each term (`RepresentativeStore`,
`Reasoner::run_with_representatives`). It never replaces a fact. It states the same
fact about representatives as well, by `eq-rep-*` from the fact that the old name
equals the new one. When two classes merge, that fact follows from the one that makes
them equal by `eq-sym` and `eq-trans`, along the links of the two terms. So each fact is
the conclusion of a rule of the catalog from facts that were there before. Only that two
literals have one value has evidence of its own, which names both. `n` equal terms take a number of facts in
proportion to `n`. `Reasoner::state_member_fact` states any other fact that follows,
with the chain that proves it. Names in the rules always represent their class; if two
of them are equal, or one and a literal with a value, the run ends with a typed error.
This run is strict. Facts about replaced names stay, and rules read them, so it also
derives what follows without equality. `Reasoner::run` applies the ten rules.

### Proofs of equal values

The premises of `dt-eq` are pairs of a literal and its value, not triples. The
shared crate has the clause for every datatype of the catalog (`OwlDatatypeRuleId`), and the
library a kind of evidence that names the rule and the two literals (`Evidence::EqualValues`).
A store that knows such pairs gives them to the reasoner with
`ReasoningStore::next_equal_values`. For any other store no two literals are equal by their
value.

## What it takes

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

For the first input of the second table, the flat rules took 6.3 s and 2.2 GB of memory;
representatives took 0.3 GB.

[Equal terms](../equal-terms.md#size-and-time) has more figures.

### What comparing values takes

In processor time. Each figure is a median of runs that alternated between an engine that compares values and one that does not, on a
shared machine whose runs differ by a few percent among themselves.

| Data | Without | With |
| --- | --- | --- |
| 1 million statements in which no rule can tell | 3.14 s | 3.17 s |
| 1.1 million statements in which no rule can tell | 2.91 s | 2.91 s |
| 1 million statements with a key, whose values each have one spelling | 3.63 s | 3.74 s |

Interpreting every number to hash its value took 8%. The digits are enough for that, so canonical forms need no
treatment of their own. Input that does have values with several spellings takes longer, as more names become equal: 19% if that
combines 1% of the members.

## How it is verified

- The output for generated graphs is the same as that of the flat rules and of a naive evaluation of them, with several numbers of
  workers and with little memory. With several spellings of values, `dt-eq` is given to the naive evaluation as facts.
- `linked` and `compact` have no two inferred facts that differ only in a spelling, but for the links of `compact`, and
  `expanded` follows from each of them.
- The answer of each policy for pairs of numbers is a table in `rdf-reasoning`, which the tests of this engine run too.
- Two different values stay apart if their hashes are made to collide. So do pairs that no policy makes equal: two moments in
  different time zones, ill-typed literals, and literals of unknown datatypes.
- Data and shapes with several spellings give the same report for every form of the output, for `check` and with a rule file, and
  the same facts with and without shapes.
