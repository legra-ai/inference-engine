---
title: Run metadata
permalink: /architecture/run-metadata/
nav_order: 27
grapharch:
  subject: urn:inference-engine:docs:run-metadata
---
# ADR 0013: Run metadata

Status: Accepted

## Context

A file with inferred facts does not say what it was made from, by which version,
or which errors its input had. That information was only on stderr and got lost.
Most people are helped by having it with the data. `triplify` already adds such
metadata to its output.

The command is also used in pipes, where one stream must carry everything and the
next command can be another run of this one.

## Decision

By default the command writes metadata after the facts, to the same stream:

| Kind | Contents | Left out by |
| --- | --- | --- |
| Quality | A `sh:ValidationReport` with one `sh:ValidationResult` per finding. | `--no-quality` |
| Provenance | The run as a `prov:Activity`: start and end, software, profile, inputs, output, earlier runs. | `--no-provenance` |
| Distribution | A `dcat:Distribution` per input: media type, size, SHA-256 checksum, and for a file its name, address and time of change. | `--no-distribution` |

`--no-metadata` leaves out all three. `--metadata-output <FILE>` writes them to
another file, and the output then holds facts only.

### One graph per run

The metadata is in a named graph of its own. N-Quads and TriG keep it apart from
the facts. N-Triples and Turtle have no named graphs, so there it is merged with
the facts, as in `triplify`. The restriction that those formats reject named
graphs in the data still holds.

The default output format on stdout is N-Quads. A stream with metadata is
therefore not valid N-Triples unless `--output-format nt` is given.

### Vocabulary and identifiers

Terms and identifiers follow the output model of `triplify`. `raw:Source`,
`raw:File` and `raw:fileName` mean the same there. An IRI is the UUIDv8 of RFC
9562, Appendix B.2, for a name:

| Resource | Namespace | Name |
| --- | --- | --- |
| an input | shared | `source/<sha256>` |
| its checksum | shared | `source/<sha256>/checksum` |
| the software | shared | `agent/inference-engine/<version>` |
| the graph, report, output and association | the run | `graph`, `report`, `output`, `association` |
| result number *n* | the run | `result/<n>` |

The shared namespace is `uuidv8(NameSpace_URL, "https://ekgf.org/ontology/raw#")`.
The same file therefore has the same IRI in the output of both commands. A run is
an event and has a time-ordered UUIDv7. Inputs with equal contents are one
resource, described once.

The checksum and size are computed over the bytes that the parser reads, so they
are available for stdin too. Stdin and other pipes have no name, address or time
of change, and none is made up. Unlike `triplify`, the command does not record a
file's Git origin.

### The validation report

Only the `rdfs` profile checks datatypes, so only it writes a report. A report
without results says `sh:conforms true`, which covers those checks and nothing
more.

| Finding ([ADR 0012](0012-datatype-errors.md)) | Focus node | Path | Value | Constraint component |
| --- | --- | --- | --- | --- |
| Ill-typed literal | subject of the triple | its predicate | the literal | `sh:DatatypeConstraintComponent` |
| Literal outside a required datatype | subject of the triple, or the literal if no single triple shows it | its predicate | the literal | `urn:inference-engine:constraint:ValueInDatatype` |
| Datatype as a value | the datatype | `rdf:type` | the other datatype | `urn:inference-engine:constraint:DatatypeIsNoValue` |
| False datatype inclusion | the datatype | `rdfs:subClassOf` | the other datatype | `urn:inference-engine:constraint:DatatypeInclusion` |
| No common value | the resource | `rdf:type` | none | `urn:inference-engine:constraint:CommonValue` |
| Unchecked literal | subject of the triple | its predicate | the literal | `urn:inference-engine:constraint:CheckableLiteral` |

The severity is `sh:Violation`, or `sh:Warning` for an unchecked literal. The
message names the datatypes. For a literal inside a triple term, the focus node
and path are those of the asserted triple that contains the term. A result about
a named graph has that graph as its `dcterms:source`.

### Pipes

A run recognizes the metadata of an earlier run in its input by structure: the
graph types a `prov:Activity`, and its name is the one that the run's UUID gives.
No other data has that form by accident. The metadata of `triplify` has it too.

Such a graph is copied to the output and never reasoned over, whatever `--emit`
selects between asserted and inferred facts. The new run records
`prov:wasInformedBy` for each earlier one. A pipeline of *n* runs therefore has
*n* records. The run is typed as `prov:Activity` even with `--no-provenance`,
since a later run needs it to recognize the graph.

N-Triples and Turtle lose the graph, so a later run cannot tell their metadata
from data. Use N-Quads, the default, between runs, or `--no-metadata`.

### Storage

Findings are rows in scratch storage and the report is written while they are
read, so its size does not depend on memory. In memory are one record per input,
of which there are at most 1024, and the UUIDs of at most 1024 earlier runs.

Metadata counts toward `--max-output-bytes`, but not toward the numbers of
asserted, inferred and emitted facts. A failed run writes none.

## Consequences

- Two runs over the same input differ in their run identifiers and times. Use
  `--no-metadata` for output that is compared byte by byte.
- The output contains the address of each input file, which includes the names of
  its directories. Use `--no-distribution` to leave it out.
