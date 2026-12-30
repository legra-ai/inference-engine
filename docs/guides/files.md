---
title: Add facts to your files
description: Infer facts from one or more RDF files, choose the output format and use pipes.
permalink: /guides/files/
parent: Guides
nav_order: 6
grapharch:
  subject: urn:inference-engine:docs:files
---
# Add facts to your files

## Use several files

The schema and the data are often in different files. Name them all:

`schema.ttl`:

```turtle
@prefix ex: <https://example.org/> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:Dog rdfs:subClassOf ex:Animal .
```

`data.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:Fido a ex:Dog .
```

```sh
inference-engine schema.ttl data.ttl --rules owl-relational --no-metadata -o complete.nt
```

`complete.nt` now has the facts of both files and what follows from them together:

```turtle
ex:Dog rdfs:subClassOf ex:Animal .
ex:Fido a ex:Dog .
ex:Fido a ex:Animal .
```

Your own files do not change.

## Get only the new facts

```sh
inference-engine schema.ttl data.ttl --rules owl-relational --no-metadata --emit inferred -o new.nt
```

```turtle
ex:Fido a ex:Animal .
```

This is useful if the data is already in a database, and you only want to add what is
missing.

## Choose the format

The extension of the file selects it, for input and for output:

| Extension | Format | Named graphs |
| --- | --- | --- |
| `.nq` | N-Quads, the default without a file name | yes |
| `.trig` | TriG | yes |
| `.nt` | N-Triples | no |
| `.ttl` | Turtle, written without short names | no |

`--input-format` and `--output-format` select it when there is no file name.

## Use it in a pipe

Without file names it reads what you send it and writes the result to the screen or to the
next command. Messages go to a separate stream, so they do not end up in the data.

```sh
cat data.ttl | inference-engine --input-format ttl --rules owl-relational --no-metadata
```

```turtle
ex:Fido a ex:Dog .
```

Nothing is added this time, as the schema was not in the pipe. Use `-` to combine a pipe
with files:

```sh
cat data.ttl | inference-engine --input-format ttl schema.ttl - --rules owl-relational --emit inferred --no-metadata
```

```turtle
ex:Fido a ex:Animal .
```

## Replace a file only on success

With `-o`, the old file stays until the new one is complete. If the command fails, nothing changes:

```sh
inference-engine schema.ttl data.ttl -o complete.nq
```

On stdout the result comes out while the command works. Add `--buffer-output` to hold it back there too, or
`--direct-output` to see it grow in the file.

## Named graphs

Each named graph is a world of its own: a fact in one graph has no effect in another. If your
schema is in one graph and your data in another, nothing follows. Put both in the
same graph, or use files without named graphs.
