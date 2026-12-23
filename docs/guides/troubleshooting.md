---
title: Something looks wrong
description: Too many facts, too few facts, or an error from inference-engine, and what to do.
permalink: /guides/troubleshooting/
parent: Guides
nav_order: 11
grapharch:
  subject: urn:inference-engine:docs:troubleshooting
---
# Something looks wrong

## I get far more facts than I expected

The default applies all rules, and the standards prescribe many small facts, such as "every
class is a subclass of itself". Use fewer rules, show only the new facts, and leave out the
description of the run:

```bash
inference-engine data.ttl --rules owl-relational --emit inferred --no-metadata
```

[Choose the rules](choose-rules.md) compares the results.

## I get no new facts

- **Is the schema included?** The command does not fetch vocabularies from the web. Name the
  file with the schema as well as the file with the data.
- **Are the names the same?** `http://example.org/Dog` and `https://example.org/Dog` are different
  names, and so are `Dog` and `dog`.
- **Are the values the same?** The numbers `7` and `7.0` match, but the number `7` and the text
  `"7"` do not. See [values that are written in several
  ways](../equal-terms.md#values-that-are-written-in-several-ways).
- **Are they in the same graph?** Facts in one [named graph](files.md#named-graphs) have no
  effect in another.
- **Do you need a rule that is not there yet?** See [what is ready](../alpha-scope.md).

## Someone became a person, or a place became a company

`rdfs:domain` and `rdfs:range` do not check anything. They conclude. If your schema says that
whoever owns something is a person, every owner becomes a person, also a company. Remove that
statement, or make it more general.

## Two different things got mixed up

A name was probably said to be equal to another, or a property was declared to have only one
value. [Work with equal terms](../equal-terms.md) shows how to find the cause, and how to turn this
off.

## "unknown RDF format"

The command goes by the extension of the file. Say which format it is if the extension does not:

```bash
inference-engine --input-format ttl data.txt -o complete.nq
```

RDF/XML and JSON-LD are not supported. Convert such files first.

## "command not found"

If you installed it with uv, run `uv tool update-shell` and open a new terminal.
[Install](../install.md) has advice for each method.

## Still stuck?

[Open an issue](https://github.com/legra-ai/inference-engine/issues) with the command, the
message and, if you can share it, a small file that shows the problem.
