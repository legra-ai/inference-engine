---
title: SPARQL 1.2 RL rules
permalink: /sparql-rl/
parent: Guides
nav_order: 12
grapharch:
  subject: urn:inference-engine:docs:sparql-rl
---
# SPARQL 1.2 RL rules

SPARQL 1.2 RL is the W3C language for rules that derive new triples. You write rules in a
file, and the command runs them over your data: alone, or together with RDFS and OWL 2 RL.

Rules can match triples, ask for their absence with `NOT`, test values with `FILTER`, calculate them
with `SET`, count and add up with `GROUP`, make new nodes, and look at your input alone with
`GROUND`. `IMPORTS` and [a few functions](#version-of-the-language) are missing.

[Rules to copy](guides/rule-examples.md) has complete examples for common questions.

**This is experimental.** The language is a working draft, so it can still change.

## Run a rule file

Some components depend on others, and one has a known vulnerability. Save this as `components.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:shop ex:dependsOn ex:database .
ex:database ex:dependsOn ex:logger .
ex:logger ex:hasVulnerability ex:log4shell .
```

Every component with a vulnerability is exposed to it, and so is everything that depends on an
exposed component. These are two rules. Save them as `exposure.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?x ex:exposedTo ?v } WHERE { ?x ex:hasVulnerability ?v }
RULE { ?x ex:exposedTo ?v } WHERE { ?x ex:dependsOn ?y . ?y ex:exposedTo ?v }
```

`RULE` has the triples to state, and `WHERE` what has to match. Run them:

```sh
inference-engine --rules exposure.srl --emit inferred --no-metadata components.ttl
```

The result has a fact for each component:

```turtle
ex:logger ex:exposedTo ex:log4shell .
ex:database ex:exposedTo ex:log4shell .
ex:shop ex:exposedTo ex:log4shell .
```

The second rule uses its own results. The engine applies all rules until they find nothing new,
so the order of the rules in the file does not matter.

A value of `--rules` is a file if it ends in `.srl` or has a folder in it, such as `./exposure`.
Several files, separated by commas or with `--rules` repeated, are one set of rules.

## Combine rules with RDFS and OWL 2 RL

A rule file replaces the default rules. Name both to have both. Save this as `ontology.ttl`:

```turtle
PREFIX ex: <https://example.org/>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
ex:uses rdfs:subPropertyOf ex:dependsOn .
ex:website ex:uses ex:shop .
```

```sh
inference-engine --rules owl2-rl,exposure.srl components.ttl ontology.ttl -o result.ttl
```

Now ask which components are exposed:

```sparql
SELECT ?x WHERE { ?x <https://example.org/exposedTo> <https://example.org/log4shell> }
```

```text
<https://example.org/logger>
<https://example.org/database>
<https://example.org/shop>
<https://example.org/website>
```

RDFS found that the website depends on the shop, and the rule went on from there. It works the
other way as well: RDFS and OWL use what your rules state.

With OWL 2 RL, terms that are [equal](equal-terms.md) are one term for your rules. After
`ex:db owl:sameAs ex:database`, a rule about `ex:db` is about `ex:database` too. The number `1` in a
rule matches `01` in the data.

## Ask for what is absent

`NOT` has patterns that must not match. A component that nothing exposes is safe. Save this rule
as `safe.srl`:

```sparql
PREFIX ex: <https://example.org/>
RULE { ?x ex:status ex:safe } WHERE { ?y ex:dependsOn ?x NOT { ?x ex:exposedTo ?v } }
```

And this as `fonts.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:shop ex:dependsOn ex:fonts .
```

```sh
inference-engine --rules exposure.srl,safe.srl --no-metadata components.ttl fonts.ttl -o safe.nq
```

```sparql
SELECT ?x WHERE { ?x <https://example.org/status> <https://example.org/safe> }
```

```text
<https://example.org/fonts>
```

The engine first finds everything that is exposed, and only then what is safe, whatever the order
of the files and rules. So a rule cannot ask for the absence of something that depends on
its own conclusion. Such rules are an error.

- A variable that has a value before the `NOT` keeps that value in it. Another one, such as `?v`
  here, stands for anything.
- `NOT` can have several patterns, also with paths and triple terms. It is true if there is no match
  for all of them together.
- `NOT` looks in the graph that the rule runs in, with all that was concluded there. That
  something is absent does not mean that it is false. Your data can be incomplete.

### `NOT` together with RDFS and OWL 2 RL

A `NOT` also sees what RDFS and OWL 2 RL conclude from your data. But these rules go on after your
rule has run, and can then conclude what the `NOT` found to be absent. For example, a rule makes
everything `ex:Safe` that is not `ex:Checked`, and the ontology says that everything safe is
checked. No result with the rule is right then.

Such a contradiction is a violation in the [validation report](cli.md#metadata-about-the-run), with the rule,
its line and the fact that matches the `NOT` now. The graph gets what RDFS or OWL 2 RL infers without your
rule files, as other rules can have used the wrong conclusion. Other graphs keep the conclusions of your
rules. The exit status is 1, and stderr explains the first such rule, also with `--no-quality` and
`--quiet`. With `--strict` the run stops instead. There are two ways to solve this:

- Run the named rules first and write the result to a file. Then run your rule file alone on that
  file.
- Change the `NOT`, so that it asks for facts that only your own rules or your data have.

If nothing is said about this, every `NOT` that a rule used is true in the result.

To be able to leave them out, a run with a `NOT` or `GROUP` together with RDFS or OWL 2 RL writes the inferred
facts of a graph only when that graph is finished.

## Test and calculate values

`FILTER` keeps the matches for which a condition is true. `SET` gives a variable a calculated value.
Save these facts as `findings.ttl`:

```turtle
PREFIX ex: <https://example.org/>
ex:logger ex:severity 9 ; ex:users 40 .
ex:fonts ex:severity 3 ; ex:users 500 .
ex:database ex:severity "unknown" ; ex:users 200 .
```

And these rules as `priority.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?x ex:status ex:urgent } WHERE { ?x ex:severity ?s FILTER(?s > 7) }

RULE { ?x ex:priority ?p } WHERE {
  ?x ex:severity ?s ; ex:users ?u
  SET(?p := ?s * ?u)
}
```

```sh
inference-engine --rules priority.srl --no-metadata findings.ttl -o priority.nq
```

```sparql
SELECT ?x ?p WHERE { ?x <https://example.org/priority> ?p }
```

```text
<https://example.org/logger> 360
<https://example.org/fonts> 1500
```

- The database has no priority: a text times a number is an error, and a match with an
  error is left out. The run goes on, without a message.
- `FILTER` and `SET` use the operators and functions of SPARQL, such as `REGEX`, `CONCAT`, `STRLEN` and
  `IF`. [Some are missing](#version-of-the-language).
- `LANGDIR`, `STRLANGDIR`, `hasLANG` and `hasLANGDIR` of SPARQL 1.2 are there too. The direction for `STRLANGDIR`
  has to be `"ltr"` or `"rtl"`, in lowercase. Anything else is an error, and the match is left out.
- A variable of a `SET` can be used after it: in a pattern, a `NOT`, another `SET` and the head.
- A rule with `SET` must not depend on its own conclusions. That is an error, as for `NOT`. RDFS and
  OWL can still lead a conclusion back to the rule, which can then go on without end.
  `--max-inferred` and `--max-steps` stop such a run.
- With OWL 2 RL, a calculated `5` is the `05` that your data has. Without it, these are two terms.
- With OWL 2 RL, equal terms have one name, and `STR(?x)` gives that one.

## Count and add up

`GROUP` puts matches into groups and calculates something for each group. This rule counts the
vulnerabilities of each component. Save it as `count.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?x ex:problems ?n } WHERE {
  GROUP BY ?x { ?x ex:exposedTo ?v } [ ?n := COUNT(*) ]
}
```

```sh
inference-engine --rules exposure.srl,count.srl --no-metadata components.ttl -o count.nq
```

```sparql
SELECT ?x ?n WHERE { ?x <https://example.org/problems> ?n }
```

```text
<https://example.org/logger> 1
<https://example.org/database> 1
<https://example.org/shop> 1
```

- The functions are `COUNT(*)`, `COUNT(DISTINCT *)`, `COUNT(?v)`, `COUNT(DISTINCT ?v)`, `SUM(?v)`, `MIN(?v)` and `MAX(?v)`. A
  group can have several, with a comma between them: `[ ?n := COUNT(*), ?most := MAX(?v) ]`.
- `COUNT(DISTINCT *)` also compares the blank nodes of the pattern and the nodes between the steps of a path such as
  `ex:p/ex:q`, as in SPARQL (SPARQL 1.2, sections 18.3.2.2 and 18.3.2.5). So it can be higher than the number of
  different values that you see.
- After the group, a rule can use the variables after `BY` and the results: in a `FILTER`, a `SET`, a
  pattern, a `NOT`, another group and the head. It cannot use the others, such as `?v` here.
- A component without a vulnerability has no group, and so no number. Without `BY` there is always
  one group, so `GROUP { ?x a ex:Bug } [ ?n := COUNT(*) ]` can give 0.
- Inside a group there can be patterns, `FILTER` and `SET`.
- `SUM` of something that is no number is an error, and the group is left out. So is `MIN` or `MAX` of
  nothing.
- `SUM` adds exactly and rounds once at the end, so the order of your data does not change the result.
- `MIN` and `MAX` can compare all terms. Blank nodes come first, then IRIs, numbers, texts and other
  literals.
- A group is complete before a rule uses it. So a rule with `GROUP` must not depend on its own
  conclusions. Together with RDFS or OWL 2 RL, a later conclusion can still change a group. The graph
  then gets no conclusions of your rules, [as for `NOT`](#not-together-with-rdfs-and-owl-2-rl).
- With OWL 2 RL, equal terms are one, so they count once.

## Look only at your input

A pattern normally sees everything: your data and what was concluded. In `NOT GROUND { ... }` it sees only
your data. That is useful for a default value, which a rule states only if you gave none. Save this
as `default.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?x ex:severity 0 } WHERE {
  ?x ex:users ?u
  NOT GROUND { ?x ex:severity ?any }
}
```

- `WHERE GROUND { ... }` does this for a whole rule, with every `NOT` and `GROUP` in it.
- Triples of a `DATA` block are not part of your input here.
- What RDFS and OWL 2 RL conclude is not either. So they do not make a `NOT GROUND` false. Only
  OWL 2 RL can do that, when two terms turn out to be equal.
- A rule can state what its own `NOT GROUND` asks for, as here. With a plain `NOT` that is an error.

## Make new nodes

A blank node in the head is a new one for each match. This rule makes one finding for each component
that is exposed to a vulnerability. Save it as `findings.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { [] a ex:Finding ; ex:component ?x ; ex:cause ?v } WHERE { ?x ex:exposedTo ?v }
```

```sh
inference-engine --rules exposure.srl,findings.srl --no-metadata components.ttl -o new.nq
```

```sparql
SELECT ?x WHERE {
  ?finding a <https://example.org/Finding> ; <https://example.org/component> ?x
}
```

```text
<https://example.org/logger>
<https://example.org/database>
<https://example.org/shop>
```

- All triples of the head share the node. Another match, rule or named graph has another one.
- The label is made from the rule and the values of the match, so it is the same in each run.
- `BNODE()` in a `SET` does the same. `BNODE("x")` gives the same node again for the same text and match.
  A pattern between two of them makes other matches, so they are two nodes then.
- `UUID()` and `STRUUID()` give other values in each run. `NOW()` is one time for the whole run, so every rule has the same.
- A triple term in the head can have variables: `RULE { ex:log ex:has <<( ?s ex:p ?o )>> }`. `TRIPLE` in
  a `SET` makes one too. A match for which it would not be valid, such as with a text as its subject,
  makes none.
- Like one with `SET`, a rule that makes something new must not depend on its own conclusions.

## What a rule can have

| In a rule | Example |
| --- | --- |
| Several triples in the head | `RULE { ?x ex:child ?y . ?y ex:parent ?x } WHERE { ... }` |
| Steps one after the other, `/`, or backwards, `^` | `WHERE { ?x ex:parent/ex:parent ?z . ?x ^ex:knows ?y }` |
| Literals and other constants | `RULE { ?x ex:risk 5 } WHERE { ?x a ex:Server }` |
| Statements about statements | `WHERE { ?who ex:says <<( ?x ex:worksFor ?y )>> }` |
| Absence, `NOT` | `WHERE { ?x a ex:Server NOT { ?x ex:owner ?anyone } }` |
| Conditions, `FILTER` | `WHERE { ?x ex:severity ?s FILTER(?s > 7) }` |
| Calculated values, `SET` | `WHERE { ?x ex:price ?p SET(?tax := ?p * 0.2) }` |
| Counts and sums, `GROUP` | `WHERE { GROUP BY ?x { ?x ex:owns ?y } [ ?n := COUNT(*) ] }` |
| Your input alone, `GROUND` | `WHERE { ?x a ex:Server NOT GROUND { ?x ex:risk ?r } }` |
| Facts of your own | `DATA { ex:logger ex:owner ex:platformTeam }` |

- The facts of `DATA` belong to the results: `--emit inferred` shows them. They hold in each graph
  that the run reasons over.
- Each named graph is reasoned over by itself. A rule never combines facts of two graphs.
- A blank node in `WHERE` matches anything, like a variable without a name.
- A blank node label in `DATA` is a node of its own file, never one of your data.
- A relative IRI is resolved like one in [an input file](cli.md): `<alice>` is
  `file:///alice`, or below the IRI of `--base`.
- With `rdfs` or `owl2-rl`, a rule must not state a literal that is wrong for its datatype, such as
  `"x"^^xsd:integer`.

## What runs

| | Read and checked | Runs |
| --- | --- | --- |
| Triple patterns, paths, triple terms, `DATA`, heads with several triples | Yes | Yes |
| `NOT` with patterns | Yes | Yes |
| `FILTER`, also in a `NOT`, and `SET` | Yes | Yes |
| A blank node in the head, or a triple term with a variable in the head | Yes | Yes |
| `GROUP` | Yes | Yes |
| `GROUND`, also in `NOT GROUND` | Yes | Yes |
| `IMPORTS` | Read only | No |

Nothing is left out silently. If a file has something that cannot run, the command stops before it
writes anything, and says what and where. [The design page](design/sparql-rl.md) explains
how rules run. A few functions and combinations are missing as well: see the
[list](#version-of-the-language).

## Which file produced a result

The [metadata](cli.md#metadata-about-the-run) of a run describes each rule file: its name, size,
checksum and Git origin. The run has it as `prov:hadPlan`, next to the named rule sets.

## Use it from Rust

The module `sparql_rl` has the same steps:

```rust
use inference_engine::reasoning::{Reasoner, RunLimits};
use inference_engine::sparql_rl::{ParseOptions, RuleLimits, RuleSet};
use std::sync::Arc;

fn reasoner(text: &str, limits: RunLimits) -> Result<Reasoner, Box<dyn std::error::Error>> {
    let size = RuleLimits::standard();
    let rules = RuleSet::parse(text, &ParseOptions::default(), &size)?;
    let rules = rules.check(&size)?.executable(&size)?;
    Ok(Reasoner::for_program(Arc::clone(rules.program()), limits))
}
```

Each step finds other mistakes, and every message starts with a line and column or
names the rule that it is about:

1. `RuleSet::parse` reads the text. It reports what does not follow the grammar.
2. `RuleSet::check` reports a variable that has no value where it is used, a name that
   is used again in another scope, and rules that depend on each other in a circle
   although one has to wait for another, for example because of a `NOT`. The result
   has the rules in layers, as the specification describes.
3. `CheckedRuleSet::executable` makes the program for the engine. It reports the first rule that
   cannot run. `CheckedRuleSet::lower` translates the complete language to Datalog programs
   and reports what has no translation.

`ParseOptions` has the base for relative IRIs. `RuleSet::union` makes one rule set of several.
`Reasoner::with_program` and `Rdfs12Closure::with_program` add a program to named rules.
`ExecutableRuleSet::rule` says which rule of the text a proof names.

A store resolves the constants of rules in `ReasoningStore::resolve_constant`, since they can be
literals, blank nodes and triple terms. For rules that look into triple terms it also needs
`TripleSource::triple_term`. When a `NOT` ends a run together with named rules, the error is
`ReasoningError::NegationOverturned`, and `ReasoningStore::overturned` gets the facts. The complete
engine reports this as a finding instead.

[The complete engine](library.md#run-the-complete-engine) runs all these programs: give them to
`Engine::rules`. `Reasoner` over a store of your own runs patterns and `NOT`. It refuses a program with
`FILTER`, `SET`, `GROUP` or new terms with `ReasoningError::UnsupportedCalculation`, since that store
does not say what the texts of its terms are. It refuses one with `GROUND` with
`ReasoningError::UnknownInput`, since the store does not say which facts are from the input.

The Python and Node packages accept rule files as the command does, among the arguments. They have
no functions of their own for rules.

## Version of the language

The grammar is that of the
[Working Draft of 14 December 2026](https://www.w3.org/TR/2026/WD-sparql12-rl-20261214/),
at revision `4b7656a19d161089b94f31fe66eaf0519ac6ba9b` of the
[editor's draft](https://github.com/w3c/data-shapes).
[The design page](design/sparql-rl.md#where-the-draft-is-not-clear) lists the points where that
draft is not clear, and how they are read here.

These parts have no translation to Datalog yet:

| Not supported yet | Reported by |
| --- | --- |
| `IMPORTS` | `check` |
| Functions named by an IRI, except the casts to `xsd:boolean`, `xsd:double`, `xsd:float`, `xsd:decimal`, `xsd:integer`, `xsd:dateTime` and `xsd:string` | `lower` |
| The function `RAND` | `lower` |
| Triple terms nested deeper than four levels | `lower` |
| A rule that depends on itself, with a `NOT` in it that reads a variable from outside only in a `FILTER` | `lower` |
| A `NOT` in a rule that could match a new blank node of its own head | `lower` |

## Rules from others

A text that nobody checked cannot exhaust a stack of 2 MiB, and the use of memory and
time has limits. Each exceeded limit is an error of its own type.

| Limit | Standard value |
| --- | --- |
| Bytes of text | 16 MiB |
| Bytes of terms, with prefixes and lists written out | 512 MiB |
| Nesting of expressions, terms and paths | 32 levels, which is also the maximum; 64 for operators without parentheses |
| Rules | 10,000 |
| Elements in the body of a rule | 1,024 |
| Comparisons to find out which rules depend on each other | 16,000,000 |

`SyntaxLimits` and `RuleLimits` change them in the library. The command uses the standard
values. A large rule set can need more comparisons for its translation than for the check.

Rules always end if you run them alone, but they can state many triples: a rule with two unrelated
patterns states one for each pair of matches. `--max-inferred` and `--max-steps` limit a run.

## How it is tested

- `tests/sparql12_rl_conformance.rs` runs the W3C tests of the same revision, which the development
  dependency `sparql-conformance` has. All 212 syntax tests, 86 well-formedness tests, 21
  stratification tests and 75 evaluation tests pass. `tests/sparql12_rl_command.rs` runs some of them
  through the command.
- `tests/datalog_cases_conformance.rs` runs the EKGF cases for Datalog that are written in SPARQL RL. They
  ask about more ways to combine rules, `NOT`, `GROUP` and `owl:sameAs`.
- `tests/sparql12_rl_texts.rs` translates the rules of each evaluation test. It also reads every text
  of the suite after a cut, and without one of its characters.
- `tests/sparql_rl_random.rs` compares generated rules, with and without `NOT`, with an evaluation
  that tries every match. `tests/sparql_rl_not_library.rs` does so for the library.
- `tests/sparql_rl_calculations.rs` has cases for `FILTER`, `SET` and new terms with equal values, named
  graphs and named rules.
- `tests/sparql_rl_not.rs`, `tests/sparql_rl_groups.rs` and `tests/sparql_rl_ground.rs` have cases for
  `NOT`, `GROUP` and `GROUND`, also with equal terms, named graphs and named rules.

[ADR 0018](adr/0018-sparql-rl-front-end.md) decides how rules are read, and
[ADR 0023](adr/0023-running-sparql-rl-rules.md) how they run. The [design page](design/sparql-rl.md) explains both.
