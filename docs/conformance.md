---
title: Conformance and testing
permalink: /conformance/
nav_order: 6
grapharch:
  subject: urn:inference-engine:docs:conformance
---
# Conformance and testing

This page says how the engine is tested against the W3C standards, and what the results do and do not
tell you. [Supported profiles](profiles.md) says which parts of each standard it has.

**RDF 1.2 and RDFS 1.2 are not complete yet.** The tests below pass, but passing a set of tests does not
prove that every possible graph is handled correctly.

## Test results

### W3C tests

| Tests | Result | What they are about |
| --- | --- | --- |
| RDF 1.2, simple entailment (`tests/rdfs_conformance.rs`) | 19 of 19 pass | Whether one graph follows from another by matching alone. |
| RDF 1.2, RDFS (the same file, and `tests/rdfs_closure_conformance.rs`) | 2 of 2 pass | Triple terms, and the range of `rdf:reifies`. |
| RDF 1.2, with extra datatypes (`tests/rdfs_conformance.rs`) | 8 of 8 pass | Seven about values of `rdf:JSON`, and one about a wrong `xsd:integer` in a triple term. |
| RDF 1.1, all 48 active tests (the same two files) | 48 of 48 pass | The older tests, run with the rules of RDF 1.2. [Each result](rdfs-inherited.md) is listed. |
| OWL 2 RL (`tests/owl2_conformance.rs`, `tests/owl2_command.rs`) | 82 of 98 checks pass | The rules cannot find what nine others expect, and seven checks are wrong themselves. [Each one](owl2-rl.md#w3c-test-cases) is explained. |
| SPARQL 1.2 RL, reading rules (`tests/sparql12_rl_conformance.rs`) | 319 of 319 pass | 212 about syntax, 86 about well-formed rules and 21 about rules with `NOT`. |
| SPARQL 1.2 RL, running rules (the same file, and `tests/sparql12_rl_command.rs`) | 75 of 75 pass | The library finds exactly the expected facts. For four cases the command is asked too. |
| W3C suites for SHACL Core 1.0 and 1.2 (`tests/shacl_conformance.rs`, `tests/shacl_command.rs`) | 270 of 270 pass, 96 of them for 1.0 | [Checking shapes](cli.md#check-data-against-shapes) gives the expected report. Shapes in the data are also given apart from it, with the same results. For two more cases for 1.0 [no answer is known to be right](#shacl-cases-without-the-expected-result). |
| W3C suites for SHACL SPARQL 1.0 and 1.2 (the same files) | 113 of 122 pass | [SPARQL in shapes](cli.md#sparql-in-shapes) gives the expected report, or refuses the query where the case wants that. [Each of the other nine](#shacl-cases-without-the-expected-result) is explained. |
| Random shapes (`src/engine/store/validation/tests/random.rs`) | All agree | For 150 random graphs with random shapes the results are the same as those of a plain evaluation, which follows the text of the standard node by node. |
| Queries in shapes (`src/engine/store/validation/tests/queries.rs`) | All agree | For 60 random graphs, eleven queries find the same as the built-in constraints that mean the same, also inside of `sh:not` and `sh:or`. |
| W3C tests for SHACL Inference Rules (`tests/shacl_conformance.rs`, `tests/shacl_command.rs`) | 48 of 48 pass | The library infers exactly the expected facts, gives the expected report, or refuses the rules where the case wants that. If the [rules](cli.md#rules-in-shacl) are in the data, they are also given apart from it, with the same result. |
| Random SHACL rules (`tests/shacl_rules_reference.rs`) | All agree | For 600 random rule sets the library infers the same as a literal reading of the draft, which runs each query for each target node in each round with another SPARQL engine, and for 300 more together with `rdfs-core`. The rules of 1,300 more have random conditions, with nested shapes. Those that never end are left out. |
| Random triple rules (`tests/shacl_triple_rules.rs`) | All agree | For 2,000 random triple rules the library infers what a plain evaluation of their node expressions gives, node by node, and it refuses or ends with an error exactly where that one fails. A rule that would fail for every node is also refused if there is no node. Rules with an expression that is not supported yet are left out. |
| Errors in node expressions (`tests/cli_sparql_errors.rs`) | All agree | `coalesce`, `if`, `&&` and `\|\|` with 29 arguments in pairs, also inside one another, give what the tables of SPARQL say. Among the arguments are failures, paths without a node or with several, and calls. |
| Random facts that are no result (`tests/shacl_taken_back.rs`) | All agree | For 600 random rule sets with [calculated values and temporary facts](cli.md#facts-that-are-not-in-the-result), a quarter of them with RDFS, the library infers what the steps of the draft give when they are followed with plain sets of facts. It ends with an error where a function fails. |

### Cases of the EKGF

The W3C has no case for many of the rules. The [EKGF](https://github.com/EKGF) has more cases, in the same open-source
crates that ask the W3C tests. Their answers come from the text of the standards.

| Tests | Result | What they are about |
| --- | --- | --- |
| Each rule of OWL 2 RL (`tests/owl2_rules_conformance.rs`) | 277 of 279 checks pass | A case for what each rule finds or forbids, and cases for what it must not find. The engine does not use a [damaged list or a chain of more than 32 properties](#ekgf-cases-without-the-expected-result). |
| Each rule of RDF and RDFS, whether a graph follows (`tests/rdfs_rules_conformance.rs`) | 232 of 279 checks pass | For the other 47 the library says that it has no answer. No answer is wrong. |
| Each rule of RDFS, all facts (`tests/rdfs_closure_conformance.rs`) | 197 of 206 checks pass | [Nine facts](#ekgf-cases-without-the-expected-result) are not in the output, because there is no end to them or because they need a value to be guessed. |
| Shapes and SHACL rules (`tests/shacl_cases_conformance.rs`) | 230 of 240 checks pass | What the W3C suites for SHACL leave out. [Each of the other ten](#ekgf-cases-without-the-expected-result) is explained. |
| Datalog rules, written in SPARQL 1.2 RL (`tests/datalog_cases_conformance.rs`) | 63 of 66 checks pass | Recursion, `NOT` in layers, aggregates, calculations, `owl:sameAs` as equality, and rules that cannot be used. For the other three the library has no answer: whether rules are recursive, or use `NOT`. No answer is wrong. For six cases the command is asked too (`tests/sparql12_rl_command.rs`). |

The Datalog cases are also there in two other notations, the one of RDFox and the classic one. The engine
does not read these, so the 112 checks in them are not run.

### Other tests for SHACL

| Tests | Result | What they are about |
| --- | --- | --- |
| W3C tests for node expressions (`tests/shacl_expressions_conformance.rs`) | 188 of 284 checks pass | The engine has [some of the expressions](cli.md#triple-rules), for rules and constraints. [What it refuses](#node-expressions-that-are-refused) is listed. No answer is wrong. |
| Tests of the [DASH](https://datashapes.org/) library (`tests/shacl_cases_conformance.rs`) | 12 of 17 checks pass | Core, and rules in the form of the [note about SHACL 1.0](https://www.w3.org/TR/shacl-af/). The engine refuses four rules with functions, and a target that is a query. |

### Our own tests

The W3C has no tests for much of what the engine does, so we wrote more. Many of them make random graphs
and compare two ways to get the answer.

| Tests | Result | What they are about |
| --- | --- | --- |
| RDF 1.2 cases from `rdf-reasoning` | 24 pass | In 16 a graph follows from another, and in 8 it does not. |
| Values of datatypes (`tests/rdf12_value_models.rs`, `tests/schema_datatype_values.rs`, `tests/schema_value_cases.rs`) | 27 pass | What follows when a datatype has few values. For example, three different things cannot all be an `xsd:boolean`. |
| RDF and RDFS (`tests/schema_value_agreement.rs`) | 600 random graphs agree | RDF and RDFS give the same answer where the standards say they must. |
| All facts of RDFS (`tests/rdfs_closure.rs`, `tests/rdfs_closure_propositions.rs`, `tests/rdfs_closure_agreement.rs`) | All agree | Two ways to find all facts agree on 240 random graphs. Of 400 random questions, the procedure that answers yes or no could decide 324, and all of those agree too. |
| Wrong values (`tests/rdfs_closure_tolerant.rs`, `tests/rdfs_closure_agreement.rs`) | 320 random graphs agree | A graph with a wrong value gets a finding. One without gets the same facts as before. |
| Metadata about the run (`tests/cli_metadata.rs`, `tests/cli_quality_link.rs`) | All pass | The [report, provenance and descriptions of the inputs](cli.md#metadata-about-the-run), in all four formats and with each option. |
| Default options (`tests/cli_defaults.rs`) | 60 random graphs agree | The output has all facts, except those that [ADR 0014](adr/0014-command-line-defaults.md) leaves out. |
| Random SPARQL RL rules (`tests/sparql_rl_random.rs`, `tests/sparql_rl_not_library.rs`) | All agree | 40 sets of rules without `NOT` and 40 with it give the same facts as a simple program that tries every match. That is also so with 1 MiB of memory, with the input in another order, and with equal names. The library does the same for 60 sets with `NOT`. |
| A real database on disk (Oxigraph with RocksDB) | 29 pass | The engine reads only the selected graph, and gives the right answer after the database is closed and opened again, and after facts are added or removed. |

### SHACL cases without the expected result

Five cases for SHACL 1.2 use a function in SPARQL that the shapes graph declares itself, with `sh:bodyExpression`. The
engine does not have such functions. It says so and gives no report:

| Case | What its function does |
| --- | --- |
| `blankNodeArgument-001` | Returns its argument. A call with a blank node has to be an error in SPARQL. |
| `instanceCount-example` | Counts the instances of a class, also those of its subclasses, with a node expression. |
| `langLabelCount-example` | Counts the labels of a node in one language, with a query. The language can be left out. |
| `singleInstanceOf-001` | Finds the only instance of a class, with a query. None or several have to be an error. |
| `spacedConcat-example` | Puts a space between two texts, with an expression in SPARQL. |

Four cases for SHACL 1.0 want something that the [draft of 1.2](https://www.w3.org/TR/shacl12-sparql/) changed. The engine
does what 1.2 says:

| Case | SHACL 1.0 | SHACL 1.2 |
| --- | --- | --- |
| `pre-binding-006`, `unsupported-sparql-004` | A sub-`SELECT` has to select `$this`. | There is no such rule, so the query is used. |
| `unsupported-sparql-002` | `VALUES` is forbidden. | It is only forbidden for a variable that has its value from outside, such as `$this`. The query is used. |
| `shapesGraph-001` | An engine can offer `$shapesGraph`, or refuse the query. | The variable is gone. The query is refused. |

In two more cases for SHACL Core 1.0, `path-strange-001` and `path-strange-002`, a path is a list and an inverse path at
once. The standard does not say what that means, and the suite for 1.2 no longer has them. The engine takes the list, as these
cases expect.

### EKGF cases without the expected result

| Case | What the engine does |
| --- | --- |
| `cls-uni-two-in-one-place` (OWL 2 RL) | A part of a list has two first members. The engine reports the list as malformed, and does not use it. |
| `prp-spo2-long` (OWL 2 RL) | The chain has more than 32 properties. The engine does not use it, and warns. |
| `axioms-container-property-only-asked`, `rdfs4-not-in-the-graph` (RDFS) | The fact is about a name that is not in the graph. There is no end to such names. |
| `beyond-proposition-only-asked`, `beyond-proposition-about-a-proposition` (RDFS) | The fact is about a triple that is not in the graph. There is no end to those either. |
| `few-negative-or-not` (RDFS), `few-both-truth-values`, `few-three-truth-values`, `few-only-zero`, `few-zero-duration` (RDF) | A value is one of a few, and the graph does not say which. The [output](adr/0009-rdfs-closure.md) has no facts that need each value to be tried. When you ask whether a graph follows under RDF, the library does try them. Under RDFS it says that it has no answer to `few-negative-or-not`. |
| `pattern-back-reference`, `pattern-back-reference-and-a-digit`, `pattern-flag-i-and-a-back-reference`, `pattern-group-without-a-number` (SHACL Core) | The engine refuses a pattern with a back-reference such as `\1`, because its [running time has no limit](adr/0025-shacl-validation.md). |
| `rule-condition-only-named` (SHACL rules) | A condition names a node, and nothing is said about it. The engine refuses the rule, since that is mostly a mistake in writing. |
| `query-many-equal-solutions` (SHACL SPARQL) | The report has at most 1,000 equal results. A note says how many there are. |

The first three cases about patterns count twice, since they are for SHACL 1.0 and 1.2. So does the last case.

### Node expressions that are refused

| Why | Checks |
| --- | --- |
| The engine does not have the expression yet: `shnex:orderBy` with `shnex:desc` (9), `flatMap` (8), `conformsToShape` (7), `intersection` (7), `filterShape` (6), `limit` (5), `offset` (5), `findFirst` (5), `matchAll` (5), `nodesMatching` (4), `remove` (4) | 65 |
| The engine has the expression, but not in this form: an expression as the class of `shnex:instancesOf`, or a condition of `shnex:if` that is neither `shnex:exists` nor a function | 2 |
| `sparql:bound` and `sparql:rand` | 2 |
| The test asks for the order of the nodes, or how often each is there. The engine can only be asked with a rule, and its facts are a set | 12 |
| The empty expression `[]`, which is not supported yet | 11 |
| The test gives a value to a variable from outside, which the library does not take | 4 |

## What an answer means

The library can tell whether one graph follows from another. There are four possible outcomes:

| Outcome | Meaning |
| --- | --- |
| Yes | The engine found a proof. |
| No | The engine found a case in which the first graph is true and the second is not. So it does not follow. |
| Not supported | The engine cannot answer this question. |
| Error | Something went wrong, such as a storage error, or a limit was reached. |

"I found no proof" is never reported as "no". The last two outcomes do not tell you anything about the
graphs. [Does one graph follow from another?](rdfs-ground.md) explains when the engine can say no.

## How we run the W3C tests

- **The original files.** The tests are a copy of the W3C files at a
  [fixed revision](https://github.com/w3c/rdf-tests/tree/7b5afb91857a9c282c03d2e45d3f76485797c901), with
  their licenses. A checksum shows if a file changes. The W3C has not approved these results.
- **No peeking.** The expected answer is only used to check the result. The engine sees neither that
  answer nor the name of the test.
- **Not supported is not a pass.** It has its own count, and so do errors.

Tests for RDF 1.2 and RDF 1.1 are counted separately. The RDF 1.1 tests run with the rules of RDF 1.2, so
they do not show that all of RDF 1.1 is supported.

## Test your own database

If you write an adapter for your own storage, test at least what our tests with a real database do:

- Close the database and open it again before you check a result.
- Add the same facts to another named graph. The answer must stay the same.
- Add a fact that matters, and the answer must change. Remove it, and the old answer must come back.
- Count the facts before and after. A question must not write any, and running rules must only write to
  the storage for results.
- Let reads fail, cancel a call, and use up a limit. None of these may look like an answer.

Our tests use small graphs. They do not show that every database works, or how fast it is.

## Run the tests yourself

```sh
cargo test --locked --test owl2_conformance --test owl2_rules_conformance --test owl2_command
cargo test --locked --test shacl_conformance --test shacl_cases_conformance --test shacl_expressions_conformance --test shacl_command
cargo test --locked --test sparql12_rl_conformance --test datalog_cases_conformance --test sparql12_rl_command
cargo test --locked --test rdfs_conformance --test rdfs_rules_conformance --test rdfs_closure_conformance
cargo test --locked --test rdf12_authored -- --nocapture
cargo test --locked --features oxigraph-disk-tests --test schema_free_ground_disk --test ordinary_schema_disk --test rdfs_closure_disk
```

The last one needs a C++ compiler and libclang. The published crate has all test files, and each release
runs the tests from that package too.

## Rules as data

`compile_profile` gives you a rule set as a program that you can store or send, as JSON or in the binary
format Postcard. Some things to know if you use it:

- Counts and sums have exact names, such as `CountAll` and `CountDistinct`. Just `Count` is an error.
- A program can come with a proof that it always ends. If that proof was made by an older version, make it
  again.
- The engine runs programs with `NOT`. If a program needs something the engine does not have, you get an
  error with the name of what is missing. Over your own storage, programs that calculate, group or make
  new terms are refused. The [complete engine](library.md#run-the-complete-engine) runs them.

[Rounds of rules](design/rounds.md#how-a-program-is-evaluated) has the details.

## Compared with the Java OWL API

The [OWL API](https://github.com/owlcs/owlapi) is what many Java programs use for OWL. This is how far the
engine is with the same tasks:

| Task in Java | In the engine |
| --- | --- |
| Ask whether something follows, or whether there is a contradiction ([`OWLReasoner`](https://github.com/owlcs/owlapi/blob/dee53400f3da0fe009bd50af1285b28095fa5178/api/src/main/java/org/semanticweb/owlapi/reasoner/OWLReasoner.java)) | Works for parts of RDF and RDFS, and with the rules of [OWL 2 RL](owl2-rl.md). OWL has a second way to define meaning, the Direct Semantics. That is not supported. |
| List the superclasses, equivalent classes, types and members of a class (`OWLReasoner`) | The facts are in the output. There are no functions to ask for them, or to get only the direct ones. |
| Explain why something follows ([`ExplanationGenerator`](https://github.com/owlcs/owlapi/blob/dee53400f3da0fe009bd50af1285b28095fa5178/tools/src/main/java/com/clarkparsia/owlapi/explanation/ExplanationGenerator.java)) | Not there yet. |

## What is missing

The library cannot yet answer every question about every RDFS graph, and it does not find every possible
contradiction. [Current capabilities](alpha-scope.md) says what works and what comes next.
