---
title: Home
description: Reads RDF data and adds the facts that follow from it. One command for files, pipes and containers.
permalink: /
nav_exclude: true
grapharch:
  subject: urn:inference-engine:docs:home
  hero: landing
  frame: marketing
  section_styles:
    three-files-and-none-mentions-a-problem: {columns: 3}
    together-they-do: {surface: muted}
    why-use-it: {columns: 3}
    what-do-you-want-to-do: {surface: muted}
    what-it-can-do: {columns: 3, card_actions: links}
  feature_sections: [why-use-it, what-it-can-do]
  resource_sections: [what-do-you-want-to-do]
  card_icons:
    works-without-setup: {name: rocket, tone: primary}
    keeps-going-when-data-is-wrong: {name: circle-check, tone: primary}
    fits-large-data-in-little-memory: {name: database, tone: primary}
    follows-the-standards: {name: layers, tone: primary}
    shows-where-the-output-came-from: {name: file-text, tone: primary}
    keeps-private-details-out: {name: shield, tone: primary}
    learn-what-inference-is: {name: lightbulb, tone: accent}
    add-the-missing-facts-to-a-file: {name: file-box, tone: accent}
    combine-different-names-for-one-thing: {name: network, tone: accent}
    find-errors-in-the-data: {name: search, tone: accent}
    use-it-from-python-or-nodejs: {name: plug, tone: accent}
    rdfs: {name: layers, tone: primary, badge: Ready}
    owl-2-rl: {name: network, tone: primary, badge: Ready}
    contradictions: {name: triangle-alert, tone: primary, badge: Ready}
    shacl-shapes: {name: circle-check, tone: primary, badge: Ready}
    sparql-12-rl: {name: sparkles, tone: accent, badge: Experimental}
    shacl-rules: {name: git-branch, tone: accent, badge: Experimental}
---
# Your data knows more than it says

inference-engine reads RDF data and adds the facts that follow from it. It is one command, free and open source, for macOS, Linux and Windows.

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

### Find errors in the data

Get a list of values that cannot be right, or that are missing.

[Check your data](../guides/check-data.md)

### Use it from Python or Node.js

Call it from a script and load the result into your own program.

[Use it from Python or Node.js](../guides/python-and-node.md)

## What it can do

### RDFS

Classes, subclasses, properties, domains and ranges. Every dog is an animal, so Fido is one too.

[Choose the rules](../guides/choose-rules.md)

### OWL 2 RL

All 78 rules: inverse and transitive properties, chains, keys, restrictions and equal names (`owl:sameAs`).

[See each rule](../owl2-rl.md)

### Contradictions

Finds facts that cannot both be true, such as one thing in two classes that share no members.

[Find contradictions](../guides/check-data.md#facts-that-contradict-each-other)

### SHACL shapes

Say what your data must look like. All of SHACL Core 1.0, the draft of 1.2, and checks in SPARQL. All 260 W3C tests for Core pass.

[Copy a shape](../guides/shape-examples.md)

### SPARQL 1.2 RL

Write your own rules. Calculate, count, or find what is missing. All 394 W3C tests pass.

[Copy a rule](../guides/rule-examples.md)

### SHACL rules

Keep rules next to your shapes, as SPARQL queries or as triples. All 49 W3C tests pass.

[Write a rule in SHACL](../guides/rule-examples.md#write-the-rule-in-shacl)

---

[See everything that works, and what comes next](../alpha-scope.md) [See the test results](../conformance.md)
