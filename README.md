# inference-engine

[![crates.io](https://img.shields.io/crates/v/inference-engine.svg)](https://crates.io/crates/inference-engine)
[![PyPI](https://img.shields.io/pypi/v/inference-engine.svg)](https://pypi.org/project/inference-engine/)
[![npm](https://img.shields.io/npm/v/inference-engine.svg)](https://www.npmjs.com/package/inference-engine)
[![CI](https://github.com/legra-ai/inference-engine/actions/workflows/ci.yml/badge.svg)](https://github.com/legra-ai/inference-engine/actions/workflows/ci.yml)
[![Documentation](https://img.shields.io/badge/docs-GraphArch-blue)](https://legra-ai.github.io/inference-engine/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

A native Rust library that derives new facts from RDF graph data. For example,
if every Dog is an Animal, the engine can infer that a known Dog is also an Animal.
Applications connect their graph database through Rust storage adapters, or use
the [command-line tool](docs/cli.md) to infer facts from RDF files.

The command accepts piped input and streams RDF output by default.
Use `--buffer-output` to withhold output until the run succeeds.
The output ends with metadata about the run and its inputs. It records no local
file path unless `--record-paths` asks for one; a file in a Git clone is named by
its remote, commit and path instead.
See the [command-line guide](docs/cli.md) for formats and failure behavior.

## Current status

Rust and the CLI run selected RDF/RDFS rules or compute the finite
[RDFS closure](docs/adr/0009-rdfs-closure.md). Deciding all RDFS 1.2 entailments
is in development, followed by OWL-RL, general Datalog and SHACL 1.2.

[Current capabilities](docs/alpha-scope.md) explains what works today and how to use
it. [Conformance and testing](docs/conformance.md) explains the test results,
their limits and the work still needed for complete standards support.

## Guides

- [Graph-set and dataset-name admission](docs/set-admission.md) — isolated indexed candidates from explicit graph declarations.

- [Graph and dataset isomorphism](docs/isomorphism.md) — complete bounded-work bijection search over caller-owned indexed scratch.

- [Install](docs/install.md) — uv, pip, pipx, Homebrew, standalone downloads, Cargo and npm.
- [Command line](docs/cli.md)
- [Selected numeric value proofs](docs/numeric-datatypes.md)
- [Current capabilities](docs/alpha-scope.md)
- [Conformance and testing](docs/conformance.md)
- [Inherited semantic test matrix](docs/rdfs-inherited.md)
- [RDF/RDFS profiles](docs/rdfs-subclass.md)
- [Source preparation](docs/rdfs-source.md)
- [Target context](docs/rdfs-context.md)
- [Proposition construction](docs/rdfs-targets.md)
- [Checked entailment decisions](docs/rdfs-ground.md)
- [RDFS decisions with schema](docs/rdfs-schema.md)
- [SHACL 1.2 controller](docs/shacl12.md)
- [Publication](docs/publication.md)
- [Kernel architecture and graph scope](docs/adr/0001-datalog-kernel-storage-and-graph-scope.md)
- [Snapshot-bound graph inspection](docs/adr/0002-rdf-graph-inspection.md)

## Contributing

See [Contributing](CONTRIBUTING.md) for development setup, documentation builds
and the pull request workflow.

## License

Licensed under either the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
or the MIT license ([LICENSE-MIT](LICENSE-MIT)), at your option.

## Snapshot-bound graph inspection

`graph_analysis::GraphInspector` queries caller-owned immutable dataset snapshots
through `DatasetSnapshot`, reusing `TripleSource` views and the bounded recursive
occurrence cursor. The named catalog retains empty graphs and checked IRI or
scoped blank names; the default graph is selected separately. Node membership
uses only asserted subjects/objects. Occurrence and groundness queries traverse
nested triple terms without asserting their contents.

Boolean results require complete cursor EOF and final cancellation checks, even
after a matching term or blank is found. Storage/cancellation/work/nesting limits
are errors. Duplicate physical records do not change logical membership. Adapter
admission, snapshot stability and catalog correctness are explicit prerequisites;
these operations do not establish graph/name uniqueness or graph isomorphism.
See [ADR 0002](docs/adr/0002-rdf-graph-inspection.md) for the contract.
