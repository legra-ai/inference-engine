---
title: SPARQL 1.2 RL rules
permalink: /sparql-rl/
parent: Rust library
nav_order: 11
grapharch:
  subject: urn:inference-engine:docs:sparql-rl
---
# SPARQL 1.2 RL rules

SPARQL 1.2 RL is the W3C language for rules that derive new triples. The Rust
module `sparql_rl` reads these rules, checks them and puts them in the order in
which they have to run. **It cannot run them yet**, and the command line does not
accept them.

This is experimental. The language is a working draft, so both the language and
these Rust types can change in any release.

```sparql
PREFIX : <http://example.org/>

RULE { ?x :exposedTo ?v } WHERE { ?x :hasVulnerability ?v }
RULE { ?x :exposedTo ?v } WHERE { ?x :dependsOn ?y . ?y :exposedTo ?v }
RULE { ?x :status :safe } WHERE { ?x a :Component NOT { ?x :exposedTo ?v } }
```

## Check a rule file

```rust
use inference_engine::sparql_rl::{ParseOptions, RuleLimits, RuleSet};

fn check(text: &str) -> Result<usize, Box<dyn std::error::Error>> {
    let limits = RuleLimits::standard();
    let rules = RuleSet::parse(text, &ParseOptions::default(), &limits)?;
    let checked = rules.check(&limits)?;
    checked.lower(&limits)?;
    Ok(checked.layers().len())
}
```

Each step finds other mistakes, and every message starts with a line and column or
names the rule that it is about:

1. `RuleSet::parse` reads the text. It reports what does not follow the grammar.
2. `RuleSet::check` reports a variable that has no value where it is used, a name that
   is used again in another scope, and rules that depend on each other in a circle
   although one has to wait for another, for example because of a `NOT`. The result
   has the rules in layers, as the specification describes.
3. `CheckedRuleSet::lower` translates the rules to Datalog programs. It reports what
   has no translation yet. Nothing is left out silently.

`ParseOptions` has the base for relative IRIs.

## What is supported

The complete grammar of the
[Working Draft of 14 December 2026](https://www.w3.org/TR/2026/WD-sparql12-rl-20261214/),
at revision `4b7656a19d161089b94f31fe66eaf0519ac6ba9b` of the
[editor's draft](https://github.com/w3c/data-shapes), can be read and checked:
`RULE`, `DATA`, `NOT`, `SET`, `GROUP`, `GROUND`, `FILTER`, triple terms, reifiers,
annotations and the paths `/` and `^`.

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

`SyntaxLimits` and `RuleLimits` change them. A large rule set can need more
comparisons for its translation than for the check.

## Evidence

`tests/sparql12_rl_w3c.rs` runs the W3C tests of the same revision: all 212 syntax
tests, 86 well-formedness tests and 21 stratification tests give the expected
outcome. The 75 evaluation tests do not run, since nothing evaluates rules yet, but
the 70 rule files of that part of the suite are read, checked and translated. This
does not show that the translation gives the right triples.

[ADR 0018](adr/0018-sparql-rl-front-end.md) has the design.
