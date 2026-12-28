---
title: Share the output safely
description: What the output of inference-engine reveals about your files, and how to control it.
permalink: /guides/share-output/
parent: Guides
nav_order: 11
grapharch:
  subject: urn:inference-engine:docs:share-output
---
# Share the output safely

After the facts, the output describes how it was made. That helps whoever receives it. This is
what it says, and what it leaves out.

| In the output | Not in the output |
| --- | --- |
| The name, size, checksum and time of change of each input file | Your account name and home folder |
| The version of the command, the rules and the time of the run | The name of your computer |
| For a file in Git: the repository, the commit and the path in it | Passwords in the address of the repository |

A private repository is named too, although nobody can open it without access. If that is a
problem, leave the description of the files out.

## Leave things out

`data.ttl`:

```turtle
@prefix ex: <https://example.org/> .
ex:Fido a ex:Dog .
```

Facts only:

```sh
inference-engine data.ttl --rules owl-relational --no-metadata
```

```turtle
ex:Fido a ex:Dog .
```

Everything except the description of the files:

```sh
inference-engine data.ttl --no-distribution -o complete.nq
```

The description in a file of its own, to keep for yourself:

```sh
inference-engine data.ttl --metadata-output run.ttl -o complete.nq
```

## Record more

For an audit you may need to know exactly which file was used. `--record-paths` adds its full
path:

```sh
inference-engine data.ttl --record-paths -o complete.nq
```

`--record-paths=hash` adds a code instead of the path. Whoever knows the path can check that it
matches, but others cannot read it. It is not a secret: a path that is easy to guess can be found.

If the description of the run holds something like an account name in a path, a line on stderr says so, also
with `--quiet`. The report then has a note about each such statement.

## What it cannot do

It does not look for personal data in your own facts. Names and addresses in the input are in the output
as well.
