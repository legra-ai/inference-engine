---
title: Run metadata
permalink: /architecture/run-metadata/
nav_order: 27
grapharch:
  subject: urn:inference-engine:docs:run-metadata
---
# ADR 0013: Run metadata

## Context

A file with inferred facts does not say what it was made from, by which version, or which errors its input had. On
stderr that information gets lost. Most people are helped by having it with the data. The command is also used in pipes,
where one stream has to carry everything and the next command can be another run of this one. Output is shared, so it must
not name the user or their folders.

## Decision

### Metadata is there by default

- **The command writes metadata after the facts, to the same stream**: the quality of the data as a SHACL validation
  report, the provenance of the run in PROV, and a DCAT description of each input.
- **Options only switch it off.** Nobody has to ask for the quality report, as nobody switches on what they do not know
  about. `--no-quality`, `--no-provenance` and `--no-distribution` leave out one kind, and `--no-metadata` all.
  `--metadata-output` writes all of it to another file.
- **The metadata of a run is in one named graph.** N-Triples and Turtle cannot name a graph, so there it is merged with
  the facts. The default format on stdout is therefore N-Quads. Named graphs in the data are still refused in the formats without them.
- **A failed run writes no metadata.** Metadata counts as output, and never as facts.
- **Memory does not depend on the number of findings.** The report is written while they are read from storage.

### Identifiers

- **An input is identified by its contents**, with the scheme of `triplify`, so the same file has the same IRI in the
  output of both commands. A run is an event and has an identifier of its own.
- **`--distribution <PATH>=<IRI>` replaces that IRI** by one of the user. No `owl:sameAs` is stated, since a second name
  would only have to be resolved again. A path that is no input, or two IRIs for one input, is a usage error.
- **Nothing is made up.** Stdin has a size and a checksum, and no name, place, time of change or Git origin.

### Privacy

- **By default no local path is anywhere in the output**, neither in the metadata nor in the facts. `--record-paths`
  records it, as an IRI or as a hash.
- **A Git remote is stated without user name, password, query and fragment.** A remote that only this machine can reach
  is not stated by default.
- **The base IRI of a file is stable and private.** It is the same in a clean and an edited clone, and shows no home
  folder, account name, or folder above those that the inputs share. Two different files never share a base. A base in the
  document wins over `--base`, and that over the default. Stdin has no base unless `--base` gives one: a relative IRI is
  then an error.
- **The run checks what it states about itself for personal data, never the data of the user.** It looks for exact
  patterns and does not guess. What it finds is a note that names the kind and never repeats the value, and a line on
  stderr, also with `--quiet`. If the input marks a dataset as sensitive or personal, the check is left out.

### The validation report

- **A run that checks something writes a report, also without a result.** `sh:conforms true` covers the checks of the run
  and nothing more. A run whose rules and shapes check nothing has none.
- **Focus node, path and value of a result are always one fact**, stated or derived. If that fact does not show the terms with the problem,
  the message names them, and withholds a name with personal data.
- **The kinds of problems have names of the
  [Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md)**, or of SHACL where
  that has one, so reports of several tools can be combined.
- **The data points to its report** with `dqv:hasQualityMetadata`.

[ADR 0028](0028-shacl-reports.md) decides what is a result and what is a note.

### Pipes

- **A run recognizes the metadata of an earlier run by its structure**, passes it on as it is, and never reasons over it.
  It names each earlier run. The type of the run is stated even with `--no-provenance`, because a later run needs it.

## Alternatives

- **Metadata only on request.** Those who need it most do not know that it exists.
- **A salted hash of a path.** The key would need management, and an auditor who knows the path could not check it.
- **The download URL of a forge as the base IRI.** It changes with every commit, and so would the facts.
- **Personal data in the metadata as a result with `sh:Warning`.** The metadata is about the run. A check that accepts no
  warnings would refuse data without a mistake.

## Consequences

- Two runs over the same input differ in their identifiers and times. Use `--no-metadata` to compare output byte by byte.
- The output names each file and, in a Git work tree, its path in the repository and its remote. `--no-distribution` leaves
  that out.
- Folder names below the folder that the inputs share can be in the facts.
- Whoever can guess a path can confirm it by its hash, so the hash hides it only from casual readers.
- N-Triples and Turtle lose the graph, so a later run takes their metadata for data.

[Design](../design/run-metadata.md) defines every term and identifier.
