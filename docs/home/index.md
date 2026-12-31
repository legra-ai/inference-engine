---
title: Home
description: Reads RDF data, adds the facts that follow from it, and finds what is wrong with it. One command for files, pipes and containers.
permalink: /
nav_exclude: true
grapharch:
  subject: urn:inference-engine:docs:home
  hero: landing
  frame: marketing
  section_styles:
    three-files-and-none-mentions-a-problem: {columns: 3}
    together-they-do: {surface: muted}
    it-also-knows-when-something-is-wrong: {columns: 2}
    why-use-it: {columns: 3}
    what-do-you-want-to-do: {surface: muted}
    what-it-can-do: {columns: 3, card_actions: links}
  feature_sections: [it-also-knows-when-something-is-wrong, why-use-it, what-it-can-do]
  resource_sections: [what-do-you-want-to-do]
  card_icons:
    values-that-cannot-be-right: {name: triangle-alert, tone: accent}
    facts-that-contradict-each-other: {name: git-branch, tone: accent}
    data-that-is-missing-or-not-allowed: {name: search, tone: accent}
    mistakes-in-the-schema: {name: layers, tone: accent}
    works-without-setup: {name: rocket, tone: primary}
    keeps-going-when-data-is-wrong: {name: circle-check, tone: primary}
    fits-large-data-in-little-memory: {name: database, tone: primary}
    follows-the-standards: {name: layers, tone: primary}
    shows-where-the-output-came-from: {name: file-text, tone: primary}
    keeps-private-details-out: {name: shield, tone: primary}
    learn-what-inference-is: {name: lightbulb, tone: accent}
    add-the-missing-facts-to-a-file: {name: file-box, tone: accent}
    combine-different-names-for-one-thing: {name: network, tone: accent}
    use-it-from-python-or-nodejs: {name: plug, tone: accent}
    rdf-12: {name: file-text, tone: primary, badge: Ready}
    rdfs: {name: layers, tone: primary, badge: Ready}
    owl-2-rl: {name: network, tone: primary, badge: Ready}
    shacl-shapes: {name: circle-check, tone: primary, badge: Ready}
    your-own-rules: {name: sparkles, tone: accent, badge: Experimental}
    shacl-rules: {name: git-branch, tone: accent, badge: Experimental}
---
# Your data knows more than it says

inference-engine reads RDF data, adds the facts that follow from it, and finds what is wrong with it. It is one command, free and open source, for macOS, Linux and Windows.

[Get started in five minutes](get-started.md) [Browse the guides](../guides/index.md)

## Three files, and none mentions a problem

Can you do business with this supplier? The answer is spread over three sources.

### Your own list

Acme Parts is a supplier, with registration number 4471.

```turtle
ex:AcmeParts a ex:Supplier ;
  ex:registrationNumber "4471" .
```

### The company register

Company 4471 belongs to 9020, which belongs to J. Doe.

```turtle
ex:Company4471
  ex:registrationNumber "4471" ;
  ex:ownedBy ex:Company9020 .
ex:Company9020 ex:ownedBy ex:J_Doe .
ex:J_Doe ex:passportNumber "X208" .
```

### The sanctions list

A John Doe is on it, with a passport number.

```turtle
ex:John_Doe a ex:SanctionedPerson ;
  ex:passportNumber "X208" .
```

## Together, they do

```turtle
ex:AcmeParts
  a ex:ControlledBySanctionedPerson .
```

inference-engine found out that Acme Parts is company 4471, that J. Doe and John Doe are one person, and that this person controls your supplier through another company. Nobody wrote that down.

You only say once what the words mean: the same number is the same company, and owners control what their companies own. That works for one supplier or a hundred thousand.

[See how it works, and run it yourself](../guides/hidden-connection.md)

## It also knows when something is wrong

inference-engine works out what your data means, and checks that too. So it finds mistakes that no single line shows, in the data and in the schema that describes it.

### Values that cannot be right

The 31st of February, "seven" as a number, or "last week" where your schema asks for a date.

### Facts that contradict each other

One file says that Tom is a kitten, another that he is a dog. Every kitten is a cat, and no cat is a dog.

### Data that is missing or not allowed

No e-mail address, two dates of birth, an unknown status. You say what you need in SHACL.

### Mistakes in the schema

A broken list, a misspelled OWL term, or a shape that nobody describes. It tells you what has no effect.

---

You get a standard SHACL report that names each problem and where it is. `inference-engine check` does only this, for example before each change is accepted.

[Check your data](../guides/check-data.md) [Copy a shape](../guides/shape-examples.md)

## Why use it

### Works without setup

Install it with uv, pip, npm, Homebrew or Cargo, and give it a file. There is no server to run and nothing to configure.

### Keeps going when data is wrong

One bad date or number does not stop the run. You get the result, and a report that lists each error.

### Fits large data in little memory

It uses all processors when they are there. When memory runs short it continues on disk: a million varied triples fit in a container with 64 MB.

### Follows the standards

The rules come from the W3C standards RDFS and OWL 2 RL. It reads and writes Turtle, TriG, N-Triples and N-Quads.

### Shows where the output came from

The output says which files went in, with their checksums, and which version and rules made it.

### Keeps private details out

Your account name and home folder do not end up in the output, unless you ask for them.

## What do you want to do?

### Learn what inference is

A short explanation with everyday examples. No knowledge of logic needed.

[What is inference?](../guides/what-is-inference.md)

### Add the missing facts to a file

Files in, files out, with everything or only the new facts.

[Add facts to your files](../guides/files.md)

### Combine different names for one thing

Two sources call the same person by different names. Bring together what each one knows.

[Work with equal terms](../equal-terms.md)

### Use it from Python or Node.js

Call it from a script and load the result into your own program.

[Use it from Python or Node.js](../guides/python-and-node.md)

## What it can do

The short names are [conformance profiles](https://ekgf.org/conformance-profiles/): exact names for parts and versions of standards.

### RDF 1.2

Facts, named graphs, facts about facts, and texts with a language and a direction.

[`rdf12`](https://ekgf.org/conformance-profiles/rdf12/) [`rdf12-turtle`](https://ekgf.org/conformance-profiles/rdf12-turtle/) [`rdf12-trig`](https://ekgf.org/conformance-profiles/rdf12-trig/) [`rdf12-n-triples`](https://ekgf.org/conformance-profiles/rdf12-n-triples/) [`rdf12-n-quads`](https://ekgf.org/conformance-profiles/rdf12-n-quads/)

### RDFS

Classes, properties, domains, ranges and datatypes. Every dog is an animal, so Fido is one too.

[`rdfs12`](https://ekgf.org/conformance-profiles/rdfs12/) [`rdf12-rdf-entailment`](https://ekgf.org/conformance-profiles/rdf12-rdf-entailment/) [`rdf12-simple-entailment`](https://ekgf.org/conformance-profiles/rdf12-simple-entailment/) [`datatypes-rdf12`](https://ekgf.org/conformance-profiles/datatypes-rdf12/)

### OWL 2 RL

All 78 rules: inverse and transitive properties, chains, keys, equal names and contradictions.

[`owl2-rl-rdf-rules`](https://ekgf.org/conformance-profiles/owl2-rl-rdf-rules/) [`owl2-rl-rdf-rules-rdfs`](https://ekgf.org/conformance-profiles/owl2-rl-rdf-rules-rdfs/) [`datatypes-owl2-rl`](https://ekgf.org/conformance-profiles/datatypes-owl2-rl/)

### SHACL shapes

Say what your data must look like, also in SPARQL. All 174 W3C tests for Core 1.2 pass.

[`shacl10-core`](https://ekgf.org/conformance-profiles/shacl10-core/) [`shacl12-core`](https://ekgf.org/conformance-profiles/shacl12-core/) [`shacl10-sparql`](https://ekgf.org/conformance-profiles/shacl10-sparql/) [`shacl12-sparql-validation`](https://ekgf.org/conformance-profiles/shacl12-sparql-validation/)

### Your own rules

Write them in SPARQL 1.2 RL: calculate, count, or find what is missing. All 394 W3C tests pass.

[`sparql12-rl`](https://ekgf.org/conformance-profiles/sparql12-rl/) [`datalog-positive`](https://ekgf.org/conformance-profiles/datalog-positive/) [`datalog-stratified`](https://ekgf.org/conformance-profiles/datalog-stratified/) [`datalog-stratified-aggregates`](https://ekgf.org/conformance-profiles/datalog-stratified-aggregates/)

### SHACL rules

Keep rules next to your shapes, as queries or as triples. All 48 W3C tests pass.

[`shacl12-inference-rules`](https://ekgf.org/conformance-profiles/shacl12-inference-rules/) [`shacl12-node-expr`](https://ekgf.org/conformance-profiles/shacl12-node-expr/) [`shacl12-sparql-node-expr`](https://ekgf.org/conformance-profiles/shacl12-sparql-node-expr/)

---

[See each profile, and what is missing](../profiles.md) [See what comes next](../alpha-scope.md)

## Formats

| Format | File | Reads | Writes |
| --- | --- | --- | --- |
| Turtle 1.1 and 1.2 | `.ttl` | ✓ | ✓ |
| TriG 1.1 and 1.2 | `.trig` | ✓ | ✓ |
| N-Triples 1.1 and 1.2 | `.nt` | ✓ | ✓ |
| N-Quads 1.1 and 1.2 | `.nq` | ✓ | ✓ |
| SHACL shapes and rules | Any of these | ✓ | |
| SPARQL 1.2 RL rules | `.srl` | ✓ | |
| SHACL report, PROV and DCAT | Any of these | | ✓ |

[See the details of each format](../profiles.md#formats)
