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

**This is experimental and a part of the language.** Rules that match triples and state
others run today. Rules with `NOT`, `FILTER`, `SET`, `GROUP` or `GROUND` are read and checked, but
[cannot run yet](#what-runs). The language is a working draft, so it can still change.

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

## What a rule can have

| In a rule | Example |
| --- | --- |
| Several triples in the head | `RULE { ?x ex:child ?y . ?y ex:parent ?x } WHERE { ... }` |
| Steps one after the other, `/`, or backwards, `^` | `WHERE { ?x ex:parent/ex:parent ?z . ?x ^ex:knows ?y }` |
| Literals and other constants | `RULE { ?x ex:risk 5 } WHERE { ?x a ex:Server }` |
| Statements about statements | `WHERE { ?who ex:says <<( ?x ex:worksFor ?y )>> }` |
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
| `NOT` | Yes | No |
| `FILTER`, `SET` | Yes | No |
| A blank node in the head, or a triple term with a variable in the head | Yes | No |
| `GROUP` | Yes | No |
| `GROUND` | Yes | No |
| `IMPORTS` | Read only | No |

Nothing is left out silently. If a file has a rule that cannot run, the command stops before it
writes anything, and says which one. For example with this `safe.srl`:

```sparql
PREFIX ex: <https://example.org/>

RULE { ?x ex:status ex:safe } WHERE { ?x a ex:Component NOT { ?x ex:exposedTo ?v } }
```

```sh
inference-engine --rules safe.srl components.ttl
```

```text
inference-engine: rule file safe.srl: line 3, column 57: in the rule at line 3, column 1, NOT is not supported yet when rules run
```

[ADR 0023](adr/0023-running-sparql-rl-rules.md) has the plan for the rest.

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
   cannot run yet. `CheckedRuleSet::lower` translates the complete language to Datalog programs
   and reports what has no translation.

`ParseOptions` has the base for relative IRIs. `RuleSet::union` makes one rule set of several.
`Reasoner::with_program` and `Rdfs12Closure::with_program` add a program to named rules.
`ExecutableRuleSet::rule` says which rule of the text a proof names.

A store resolves the constants of rules in `ReasoningStore::resolve_constant`, since they can be
literals, blank nodes and triple terms. For rules that look into triple terms it also needs
`TripleSource::triple_term`.

The Python and Node packages accept rule files as the command does, among the arguments. They have
no functions of their own for rules.

## Version of the language

The grammar is that of the
[Working Draft of 14 December 2026](https://www.w3.org/TR/2026/WD-sparql12-rl-20261214/),
at revision `4b7656a19d161089b94f31fe66eaf0519ac6ba9b` of the
[editor's draft](https://github.com/w3c/data-shapes).
[ADR 0018](adr/0018-sparql-rl-front-end.md#where-the-draft-is-not-clear) lists the points where that
draft is not clear, and how they are read here.

These parts have no translation to Datalog yet:

| Not supported yet | Reported by |
| --- | --- |
| `IMPORTS` | `check` |
| `NOW()`, `BNODE` with an argument, `LANGDIR`, `STRLANGDIR`, `hasLANG`, `hasLANGDIR` | `lower` |
| Functions named by an IRI, except the casts to `xsd:boolean`, `xsd:double`, `xsd:float`, `xsd:decimal`, `xsd:integer`, `xsd:dateTime` and `xsd:string` | `lower` |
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

Rules without new terms always end, but they can state many triples: a rule with two unrelated
patterns states one for each pair of matches. `--max-inferred` and `--max-steps` limit a run.

## Evidence

- `tests/sparql12_rl_w3c.rs` runs the W3C tests of the same revision for reading rules: all 212
  syntax tests, 86 well-formedness tests and 21 stratification tests give the expected outcome.
- `tests/sparql12_rl_evaluation.rs` runs the 75 evaluation tests through the command. 17 pass. The
  rules of the other 58 use a part that cannot run yet, and the test has the reason for each.
- `tests/sparql_rl_random.rs` compares generated rules with an evaluation that tries every match.

[ADR 0018](adr/0018-sparql-rl-front-end.md) has the design of the reader, and
[ADR 0023](adr/0023-running-sparql-rl-rules.md) that of the execution.
