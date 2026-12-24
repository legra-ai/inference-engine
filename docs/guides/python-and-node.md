---
title: Use it from Python or Node.js
description: Call inference-engine from a Python or Node.js program and load the result.
permalink: /guides/python-and-node/
parent: Guides
nav_order: 8
grapharch:
  subject: urn:inference-engine:docs:python-and-node
---
# Use it from Python or Node.js

The packages for Python and Node.js contain the same command. A program sends it RDF and reads
the result.

## Python

```bash
pip install inference-engine rdflib
```

This adds the inferred facts to an [RDFLib](https://rdflib.readthedocs.io/) graph:

```python
import subprocess
import sys

from rdflib import Graph

graph = Graph().parse("pets.ttl")

result = subprocess.run(
    [sys.executable, "-m", "inference_engine",
     "--rules", "owl-relational", "--no-metadata", "--output-format", "nt"],
    input=graph.serialize(format="nt"),
    stdout=subprocess.PIPE, encoding="utf-8", check=True,
)
graph.parse(data=result.stdout, format="nt")

print(len(graph), "facts")
```

With the `pets.ttl` of [Get started](../home/get-started.md) it prints `8 facts`: five of yours
and three new ones. `check=True` raises an error if the command fails.

If the graph has blank nodes, load the result into a new `Graph()` instead. Their
names can change, so the same node could otherwise be there twice.

## Node.js

```bash
npm install inference-engine
```

```javascript
const { execFileSync } = require('node:child_process');

const facts = execFileSync(process.execPath, [
  require.resolve('inference-engine/cli.cjs'),
  'pets.ttl', '--rules', 'owl-relational', '--no-metadata', '--output-format', 'nt',
], { encoding: 'utf8', maxBuffer: 1024 ** 3 });

console.log(facts.trim().split('\n').length, 'facts');
```

For large results, write to a file with `-o` and read that.

## Rules of your own

The value of `--rules` can also be a file with [SPARQL 1.2 RL rules](../sparql-rl.md), in both
languages.

## Rust

Applications in Rust can connect the engine to their own storage. See
[the Rust library](../library.md).
