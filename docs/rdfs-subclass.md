---
title: Rule sets
permalink: /rdfs-subclass/
nav_order: 5
grapharch:
  subject: urn:inference-engine:docs:rdfs-subclass
---
# Rule sets for developers

This page is for developers who use the rules from Rust, on their own storage. For the command, see
[Select rules](cli.md#select-rules).

## Choose the rules

A `RuleBlock` is a set of rules, and has the same name as on the command line. A `RuleSelection` combines blocks, and
adds the ones that they need. An `ExecutionProfile` is a fixed choice with a name.

| Rules | In Rust | What it has |
| --- | --- | --- |
| `rdfs-subclass` | `ExecutionProfile::RdfsSubclass` | `rdfs9` and `rdfs11`: classes and their subclasses. |
| `rdfs-core` | `ExecutionProfile::RdfsCore` | Fourteen rules of RDF and RDFS, also about subproperties, domains and ranges. |
| `owl-relational` | `RuleBlock::OwlRelational` | The rules of OWL 2 RL without lists and `owl:sameAs`. |
| `owl-equality` | `RuleBlock::OwlEquality` | `owl:sameAs`, and what makes things the same. |
| `owl-lists` | `RuleBlock::OwlLists` | Seven rules about chains, intersections, unions and `owl:oneOf`. |
| `owl-consistency` | `RuleBlock::OwlConsistency` | Sixteen rules that find contradictions. |
| `owl2-rl` | `ExecutionProfile::Owl2Rl` | All rules of OWL 2 RL. See [below](#the-profile-owl2-rl). |
| `rdfs` | `entailment::Rdfs12Closure` | Everything that follows under RDFS. See [below](#the-complete-closure). |

`Reasoner` only runs rules. It does not add the facts that a standard always states, and it does not know datatypes.
That is why `ExecutionProfile` refuses the name `rdfs`: rules alone are not all of RDFS. It refuses names that it does
not know too.

For example, with `rdfs-subclass` these facts:

```turtle
ex:Person rdfs:subClassOf ex:Agent .
ex:Agent rdfs:subClassOf ex:Thing .
ex:alice rdf:type ex:Person .
```

give these new ones:

```turtle
ex:Person rdfs:subClassOf ex:Thing .
ex:alice rdf:type ex:Agent, ex:Thing .
```

A fact that you stated yourself is never in the result as a new fact, also if it follows. Classes may be subclasses of
each other in a circle.

## Run them

```rust
use inference_engine::reasoning::{
    ExecutionProfile, Reasoner, ReasoningError, ReasoningStore, RunLimits, RunReport,
};
use std::num::{NonZeroU32, NonZeroU64};

async fn infer<S: ReasoningStore>(store: &mut S)
    -> Result<RunReport, ReasoningError<S::Error>>
{
    let limits = RunLimits::new(
        NonZeroU32::new(128).unwrap(),
        NonZeroU64::new(1_000_000).unwrap(),
        NonZeroU64::new(100_000_000).unwrap(),
    );
    Reasoner::new(ExecutionProfile::RdfsSubclass, limits).run(store).await
}
```

The three limits are for the rounds, the new facts and the work. Choose them for your data. The last round, which adds
nothing, counts too. If a limit is reached, the run ends with an error before it stores a fact too many.

- `Reasoner::for_rules` runs a `RuleSelection`.
- `Reasoner::for_program` runs [rules of your own](#rules-of-your-own).
- `Reasoner::run_with_representatives` gives each fact once for a group of equal terms. Your store has to implement
  `RepresentativeStore`.
- `Reasoner::run_with_violations` reports every contradiction to an `OwlViolationSink`. `Reasoner::run` stops at the
  first one, with `ReasoningError::Inconsistent`.
- `RuleSelection::read_terms` lists the IRIs that the rules look at. No rule does anything with other terms of OWL.

### Rules of your own

`RuleProgram::try_new` takes a Datalog program of `datalog-structural-model` about triples. A rule can have any number of
conditions. A condition can have a `NOT` if it is a single triple without triple terms, and if no rules depend on each
other in a circle through a `NOT`. Anything else, such as counting, is refused with a `ProgramError` that names the rule.
A proof names a rule of your program by its position. See [ADR 0016](adr/0016-one-rule-program-form.md), or write your
rules in [SPARQL 1.2 RL](sparql-rl.md#use-it-from-rust).

## Rules of OWL that need more from your store

**Lists.** The engine reads each list and makes a rule for it. If a list is broken, it calls
`ReasoningStore::malformed_list`, and goes on without that list unless you decide otherwise. A property chain with more than 32
properties is not used, and `ReasoningStore::malformed_list` tells you so. The same holds for a key (`owl:hasKey`), unless your store
keeps one name for equal terms, as described below.

**At most 0, or at most 1.** The rules need to know which literals have the value 0 or 1, so your store implements
`ReasoningStore::cardinality`. If it cannot tell, you get `ReasoningError::UnknownCardinality`.

**All different, all disjoint.** For these lists, the engine compares each member with all others. That is slow for long
lists. If you implement `ReasoningStore::begin_pairs`, your store can find the pairs in a faster way.

**Equal terms.** Normally `owl:sameAs` works as plain rules. With `n` equal terms you then get `n²` links, and each fact
`n` times. If you implement `ReasoningStore::begin_equality`, the store can keep one name for each group instead, as the
command does. See [ADR 0017](adr/0017-owl2-rl-beyond-the-relational-core.md).

**Equal values.** To take `1` and `01` as the same, implement `ReasoningStore::next_equal_values`. It gives pairs of
literals with the same value. `rdf_reasoning::RdfSelectedValue::into_identity` compares them, with a
`NumericIdentityPolicy`. Without it, a literal is only equal to itself.

### The profile `owl2-rl`

OWL 2 RL also has datatypes and facts that are always true, so rules alone are not enough.
`Rdfs12Closure::with_profile(ExecutionProfile::Owl2Rl, map)` gives you all of it, and `map` can add more datatypes. `Rdfs12Closure::profile` tells you
whether a closure has all of it. `ExecutionProfile::Owl2Rl.profile()` is `None`, since no list of plain rules can stand for
it. [OWL 2 RL](owl2-rl.md) lists the 78 rules. There is no `owl-horst`.

## The complete closure

`entailment::Rdfs12Closure` finds everything that follows from a graph under RDFS: the facts that the standard always
states, the fourteen rules, the types of literals, `rdf:_1` and so on for those in the graph, and a member for each class
that must have one. If the graph has a contradiction, it says which facts cause it. This is what `--rules rdfs` runs.
`Rdfs12Closure::with_rules` adds other blocks.

It does not store that a triple term is an `rdfs:Proposition`. `Rdfs12PropositionView` answers that over a finished
closure.

Your store also implements `Rdf12WitnessStore`, and access to its terms needs `LiteralTermAccess` and
`Rdf12ContainerAccess`. [ADR 0009](adr/0009-rdfs-closure.md) says exactly what it gives and when that is complete.

## The parts it is made of

Most applications do not need these. [Source preparation](rdfs-source.md) and the pages after it use them in the right
order. By itself, none of them tells you whether a graph follows from another. If one fails, throw away all facts that it
added.

| Type | What it does | Good to know |
| --- | --- | --- |
| `Rdf12AxiomSeeder` | Adds the facts that a standard always states. `seed_family` has nine for RDF, 41 for RDFS and three for datatypes. `seed_container` adds four for one of `rdf:_1`, `rdf:_2` and so on. | You say which of `rdf:_1` and so on you need. There is no end to them. |
| `seed_existential` (same type) | Adds a blank node to each class that must have a member. | Make a node once per class and run, and keep it. It must not be a node of your data or of the question. |
| `Rdf12LiteralValidator` | Checks one literal. `validate` gives an error if it is wrong, and `inspect` tells you what is wrong. | It reads 4 KiB at a time, and always to the end. Unknown datatypes are not checked. |
| `Rdf12LiteralTyper` | Adds the type of each literal. | Say whether a literal is from your data or from the question (`LiteralRole`). A wrong literal in the question is no contradiction in your data. |
| `Rdf12OccurrenceCursor` | Goes through all terms, also inside triple terms, and says where each one is. | It does not count the datatype of a literal as a term. |
| `Rdf12OccurrenceTyper` | Adds that these terms are resources, and for your own data also that predicates are properties. | For the question it only does the first. |
| `Rdf12PropositionConstructor` | Adds that a triple term is a proposition, if its parts have the right types. `run_candidates` only looks at the terms that you give. | It does not use its own new facts. The triple inside the term does not become a fact. |
| `Rdf12DatatypeConflictChecker` | Finds terms that are in two of the three basic text datatypes. | Run it on the closure of your data, before you add anything for a question. |
| `entailment::SimpleEntailment` | Matches one graph with another. A blank node in the question can stand for any term, and for the same one everywhere. | It does not compare values and adds no facts. |

All of them have limits for the work and the new facts. They can be cancelled, and their futures are `Send`. Two copies of
the same new fact count once.

## Database adapter

To use your own storage, implement `ReasoningStore`, `TripleSource` and `TripleCursor`. `tests/subclass.rs` has a small
example, which is not meant for real use.

**Terms and triples**

- A term can be a number from your database or a complete RDF term. It has to be `Clone + Eq + Send + Sync`.
- A triple is `[Term; 3]`: subject, predicate, object. A pattern is `[Option<Term>; 3]`, where `None` matches everything.
- `resolve_iri` gives the term for an IRI in a rule.
- Keep terms exactly as they are: blank nodes with their document, and literals with their spelling, language and
  datatype.
- Some new facts are not valid RDF, such as one with a literal as its subject. Store them, because other rules can need
  them. If you cannot, return an error.

**Reading**

- `snapshot` gives a view of all facts so far that does not change when you write later. A round reads from one view.
- `scan` opens a cursor for a pattern. Every row has to fit the pattern, or the run ends with `InvalidProbe`. Use an index:
  a rule can have up to 65 cursors open.
- `next` gives one triple. Return `None` only when there really are no more, and an error if reading failed.
- `scan_added` gives only the facts that were added since an earlier view. It is optional, and makes later rounds much
  faster. It must be exact. See [ADR 0011](adr/0011-incremental-rounds.md).
- `contains` looks in all facts, also those added since the last `snapshot`.

**Writing**

- `insert_inferred` stores a new fact, and returns `true` only if it was not there yet. If you stated the fact yourself, it
  stays yours.
- `stage` and `settle` do the same for many facts at once. They are optional.
- Each fact comes with `Evidence`: the rule and the facts that it used, or the standard that states it. This is one reason,
  not all reasons, and it can be another one in the next run.
- Keep the new facts and their indexes on disk if they can be many.

**Which graph**

The engine does not choose a graph. You decide whether it sees one graph or several together. Do not show it graphs that do
not belong to the question, such as the results of an earlier run.

## Use the result

Start each run with only your own facts, and an empty place for the new ones. Never start with the results of an earlier
run.

`run` gives a `RunReport` only if it finished. If it fails, some new facts can already be stored. Remove them.

Before you publish the new facts, check that your data has not changed in the meantime. Then add them in one step. Store
with them which data and graphs they came from, the rules (`profile().name()`, `revision()` and `rules()`), the versions
(`implementation_version()` and `rule_catalogue()`) and your limits.

If your data, the rules or the version of the engine changes, run it again and replace the old new facts completely. Keep
your own facts separate.

Python and Node.js can only show what is in a rule set. They cannot run it on your storage.
