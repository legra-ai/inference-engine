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
| Distribution | A `dcat:Distribution` per input: media type, size, SHA-256 checksum, and for a file its name, time of change and Git origin. | `--no-distribution` |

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
| the graph, report, output, inputs and association | the run | `graph`, `report`, `output`, `input`, `association` |
| result number *n* | the run | `result/<n>` |

The shared namespace is `uuidv8(NameSpace_URL, "https://ekgf.org/ontology/raw#")`.
The same file therefore has the same IRI in the output of both commands. A run is
an event and has a time-ordered UUIDv7. Inputs with equal contents are one
resource, described once.

`--distribution <PATH>=<IRI>` gives an input an IRI of the user's own, such as
the IRI that a catalogue already has for it, and that IRI is used instead of the
UUIDv8: no `owl:sameAs` is stated, since a second name would only have to be
resolved again. `PATH` is an input as given on the command line, or another
spelling of the same file, and `-` is stdin. The text is split at the first `=`
that an absolute IRI follows, so a path may contain `=` and the IRI a query. An
IRI that is not absolute, a `PATH` that is no input and two IRIs for one input
are usage errors. The path itself is never written. Inputs are described once
per IRI, so inputs with equal contents but different IRIs are two resources.
The checksum keeps its UUIDv8.

The checksum and size are computed over the bytes that the parser reads, so they
are available for stdin too. Stdin and other pipes have no name, location, Git
origin or time of change, and none is made up.

### Local paths

Output is shared, and a path such as
`file:///Users/<name>/Work/clients/<client>/export.ttl` names a user, a client
and folders. By default no local path is anywhere in the output: neither in the
metadata nor in the facts. `--record-paths[=MODE]` records the path of each input
file, for forensic and audit use:

| Mode | `prov:atLocation` of the input |
| --- | --- |
| none (default) | not stated |
| `full`, also bare `--record-paths` | the `file:` IRI of the canonical path |
| `hash` | the shared-namespace UUIDv8 of `location/<pathsha256>` |

The canonical path is absolute, with symbolic links resolved. `<pathsha256>` is
the lowercase hex SHA-256 of its bytes: the raw bytes of the path on Unix, UTF-8
elsewhere. The location is a `prov:Location` with an `spdx:checksum`, the UUIDv8
of `location/<pathsha256>/checksum`, which states the SHA-256 algorithm and the
`xsd:hexBinary` value as the file checksum does. The hash is not salted: a key
would need key management, and an auditor who knows the path could not check it
without the key. Whoever can guess a path, from likely user and client names, can
confirm it, so `hash` hides paths only from casual readers. A local path is never
a `dcat:downloadURL`. The option has no effect with `--no-distribution` and none
on stdin.

### Git origin

A file in a Git work tree has an origin: the work tree's `HEAD` commit, the
file's path in it, the Git blob id of the bytes that were read, and whether they
differ from the blob in `HEAD`; an untracked file differs. The default fetch
remote is stated without its user and password, since tokens are often in the
user part and ssh user names can be personal; an HTTP query and fragment are
dropped too. A `git`, `ssh`, `http` or `https` remote with a host is usable; any
other remote, such as a path, a `file:` URL or a remote helper, is local.

| Term | Value | Stated |
| --- | --- | --- |
| `raw:gitRepository` | the remote, as a plain literal | with a usable remote; in `full` also a local-path remote, verbatim |
| `prov:wasDerivedFrom` | the remote, if it is a URL and not scp-style | with a usable remote |
| `raw:gitCommit`, `raw:gitPath`, `raw:gitModified`, `raw:gitBlob` | commit id, `/`-separated path, boolean, blob id | with a usable remote, or in `full` |
| `dcat:downloadURL` | the forge URL of the file at the commit | unmodified, on a known forge |

The known forges are `github.com`
(`https://raw.githubusercontent.com/<owner>/<repo>/<commit>/<path>`), `gitlab.com`
(`https://gitlab.com/<namespace>/<repo>/-/raw/<commit>/<path>`), `codeberg.org`
(`https://codeberg.org/<owner>/<repo>/raw/commit/<commit>/<path>`) and
`bitbucket.org` (`https://bitbucket.org/<owner>/<repo>/raw/<commit>/<path>`), over
https, ssh or scp-style remotes. A trailing `.git` is removed and each path
segment is percent-encoded.

### Base IRI

Relative IRIs in Turtle and TriG resolve against a base IRI, which then appears
in the facts. It has to be stable, so that a file has the same IRIs in a clean
and an edited clone, and private, so that the facts name no folder of the user.
The base of a file is `file:///` followed by its canonical path below the
folder of its group. Inputs are grouped by the private folder they are in: a
home folder (`/Users/<x>`, `/home/<x>`, `/root`, `<drive>:\Users\<x>`), or else
the top folder below the root of their drive. The folder of a group is the
deepest folder that its files share, so no home folder, account name or folder
above the group shows. A single input `r.ttl` has the base `file:///r.ttl`.
Within a group, equally named files in different folders keep distinct IRIs,
references between files such as `<other.ttl#x>` resolve to the IRIs that file
has, and `..` above the group's folder stops there, as RFC 3986 requires.

With more than one group, every group gets a number as the first segment of its
paths, `1` and up in the order in which the input list first names a file of
it: `/tmp/x/a.ttl` and `/Users/alice/r.ttl` give `file:///1/a.ttl` and
`file:///2/r.ttl`. The paths of a single group are numbered too when one of them
starts like a home folder. Numbers are the same for the same command line, and
because all groups are numbered, a real folder called `1` cannot collide with
one. Two different files therefore never share a base. References between
groups do not resolve. The home-folder notion is the one of the personal-data
check below, and every base is checked with it before it is used. Path segments
are percent-encoded.

Folder names below the folder of a group do appear when several inputs of a
group are in different folders: `a/r.ttl` and `b/r.ttl` show `a` and `b`. Give
each input its own run, or an `@base`, to avoid that.

`--base <IRI>` replaces `file:///` with an absolute IRI without query or
fragment that ends with `/`: each file's base is its path below its group, and
group number if any, below that IRI. Stdin has `--base` itself as its base, and
none without it: a relative IRI there fails with an error that names `--base`.
With `--record-paths=full` and no `--base`, a file's base is its absolute `file:`
IRI, which the metadata records too. A base in the document, `@base` or `BASE`,
wins over all of these. The forge URL is provenance only.

### The validation report

Only `rdfs` checks datatypes, only `owl-equality` checks equal terms and only
`owl-consistency` applies the inconsistency rules of OWL 2 RL, so only runs with one of
these write a report. A report
without results says `sh:conforms true`, which covers those checks and nothing
more.

The graph of the run is then a `dqv:QualityMetadata` of the
[Data Quality Vocabulary](https://www.w3.org/TR/vocab-dqv/), and the data that
the report is about states `dqv:hasQualityMetadata` with the graph:

| Inputs | Subject |
| --- | --- |
| one, or several with one IRI | the input's `dcat:Distribution` |
| several | a `dcat:Dataset` of the run (`input`) with each input as `dcat:distribution` |
| any, in a run that writes facts | also the output `dcat:Dataset` |

`check` writes no output dataset, so its link is the same as that of a normal run
over the same inputs, less the output. The link is written with the report, so
`--no-quality` leaves it out and `--no-distribution` and `--no-provenance` do not;
the output is then typed `dcat:Dataset` by the link itself. With
`--metadata-output` the graph keeps its IRI in the other file.

| Finding ([ADR 0012](0012-datatype-errors.md)) | Focus node | Path | Value | Constraint component |
| --- | --- | --- | --- | --- |
| Ill-typed literal | subject of the triple | its predicate | the literal | `sh:DatatypeConstraintComponent` |
| Literal outside a required datatype | subject of the triple, or the literal if no single triple shows it | its predicate | the literal | `ekg-data-quality:ValueOutsideDatatype` |
| Datatype as a value | the datatype | `rdf:type` | the other datatype | `ekg-data-quality:DatatypeUsedAsValue` |
| False datatype inclusion | the datatype | `rdfs:subClassOf` | the other datatype | `ekg-data-quality:FalseDatatypeInclusion` |
| No common value | the resource | `rdf:type` | none | `ekg-data-quality:NoCommonDatatypeValue` |
| Equal, but stated to be different, in pairs or in a list ([ADR 0017](0017-owl2-rl-beyond-the-relational-core.md)) | subject of the statement that makes the terms equal | its predicate | its object | `ekg-data-quality:SameAndDifferent` |
| Equal literals with different values | subject of the statement that makes them equal | its predicate | its object | `ekg-data-quality:EqualLiteralsWithDifferentValues` |
| Equal, but each with a fixed meaning in RDF | subject of the statement that makes the terms equal | its predicate | its object | `ekg-data-quality:EqualTermsWithFixedMeanings` |
| A contradiction among more equal terms than fit in memory | subject of one of the statements that make them equal | its predicate | its object | `ekg-data-quality:UnresolvedContradictions` |
| Irreflexive property | the term | the property | the term | `ekg-data-quality:IrreflexivePropertyWithSelf` |
| Asymmetric property | subject of one of the two statements | the property | its object | `ekg-data-quality:AsymmetricPropertyBothWays` |
| Disjoint properties, in pairs or in a list | subject of the statement | one of the properties | its object | `ekg-data-quality:DisjointPropertiesSharePair` |
| Disjoint classes, in pairs or in a list | the member | `rdf:type` | one of the classes | `ekg-data-quality:MemberOfDisjointClasses` |
| Class and complement | the member | `rdf:type` | one of the classes | `ekg-data-quality:MemberOfClassAndComplement` |
| Member of `owl:Nothing` | the member | `rdf:type` | `owl:Nothing` | `ekg-data-quality:MemberOfNothing` |
| Denied statement | its subject | its predicate | its object | `ekg-data-quality:DeniedStatementHolds` |
| Value where the maximum is 0 | subject of the statement | its predicate | its object | `ekg-data-quality:ValueWhereNoneAllowed` |
| Later facts made a `NOT` or `GROUP` of a rule wrong ([ADR 0023](0023-running-sparql-rl-rules.md)) | subject of the first fact that tells, or the report if there is none | its predicate | its object | `ekg-data-quality:RuleOverturnedByLaterFacts` |
| Unchecked literal | subject of the triple | its predicate | the literal | `ekg-data-quality:UncheckedLiteral` |
| Personal data in the run's metadata | subject of the statement | its predicate | none | `ekg-data-quality:UndeclaredPersonalData` |

The prefix `ekg-data-quality:` is `https://ekgf.org/ontology/data-quality#`, the
[Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md)
of the EKGF. Reports of other tools use the same names. SHACL has a name for the first
kind, so the ontology has none.

For disjoint properties and classes, complements, denied statements and maximum
cardinalities, `sh:sourceConstraint` is what the statement contradicts: the other property
or class, the negative property assertion, or the restriction.

The severity is `sh:Violation`, or `sh:Warning` for an unchecked literal. Personal data is a
note and has none. The
message names the datatypes. A result about a named graph has that graph as its `dcterms:source`.

Focus node, path and value of a result are always one fact, stated or derived. Some statements
do not show the terms with the problem: a key, a restriction or an inverse functional property makes two members equal, and a literal
can be inside a triple term. The message then names the two terms, or the literal. It
withholds a name with personal data as the lines on stderr do, because messages are copied to
logs.

One key can make very many members equal that are all different. Each term is shown with the first term that it cannot equal,
and not with all of them, so a statement has no more results than such terms.

### Personal data in the metadata

The run checks what it states about itself, never the user's data, for personal
data of four exact kinds:

| Kind | Pattern |
| --- | --- |
| a local account name in a path | `/Users/<x>`, `/home/<x>` or `<drive>:\Users\<x>`, also in percent-decoded `file:` IRIs |
| the host name | the machine's current host name, case-insensitive, as a whole label |
| an e-mail address | `local@domain.tld` |
| a credential in a URL | a user or password in an `http`, `https` or `ssh` URL, or a query parameter `token`, `access_token`, `private_token`, `password`, `key`, `secret` or `sig` |

There is no guessing. Each statement with such a subject or object adds a note
to the validation report ([ADR 0028](0028-shacl-reports.md)): constraint component
`ekg-data-quality:UndeclaredPersonalData`, the statement's subject as focus
node and its predicate as path, and a message that names the kind only. The
note has no `sh:value`, so the report does not repeat the data. The typical cause is
`--record-paths=full`. A line on stderr names the kinds as well, also with `--quiet`.

At first this was a result with severity `sh:Warning`, so `sh:conforms` was `false`. But the metadata is
about the run, and says nothing about the data that was checked. A check that accepts no warnings
would refuse data without a mistake. The line on stderr is new, so that nobody has to look at the
report before sharing it.

The check is left out when the input marks a dataset as sensitive or personal:
when any graph, data or earlier metadata, has a statement with
`dprod:informationSensitivityClassification`
(`https://ekgf.github.io/dprod/`) or `dpv:hasPersonalDataCategory`
(`https://w3id.org/dpv#`). Only profiles with a report, `rdfs`, write these
notes, and `--no-quality` leaves them out. At most 1024 are reported.

### Pipes

A run recognizes the metadata of an earlier run in its input by structure: the
graph types a `prov:Activity`, and its name is the one that the run's UUID gives.
No other data has that form by accident. The metadata of `triplify` has it too.

Such a graph is copied to the output verbatim, with any location that the
earlier run recorded, and never reasoned over, whatever `--emit`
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
- Output contains no local path by default. It names each file and states its
  time of change, and in a Git work tree its repository-relative path and remote.
  Use `--no-distribution` to leave all of that out.
- Relative IRIs in files resolve to `file:///` IRIs below the folder of their
  group, which show no home folder or folder above the group, but do show
  folder names below it.
