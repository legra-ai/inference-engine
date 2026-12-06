# inference-engine

[![crates.io](https://img.shields.io/crates/v/inference-engine.svg)](https://crates.io/crates/inference-engine)
[![PyPI](https://img.shields.io/pypi/v/inference-engine.svg)](https://pypi.org/project/inference-engine/)
[![npm](https://img.shields.io/npm/v/inference-engine/alpha.svg)](https://www.npmjs.com/package/inference-engine)
[![CI](https://github.com/legra-ai/inference-engine/actions/workflows/ci.yml/badge.svg)](https://github.com/legra-ai/inference-engine/actions/workflows/ci.yml)
[![Documentation](https://img.shields.io/badge/docs-GraphArch-blue)](https://legra-ai.github.io/inference-engine/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

A native Rust library that derives new facts from RDF graph data. For example,
if every Dog is an Animal, the engine can infer that a known Dog is also an Animal.
Applications connect their graph database through Rust storage adapters, or use
the [command-line tool](docs/cli.md) to infer facts from RDF files.

The command accepts piped input and streams RDF output by default.
Use `--buffer-output` to withhold output until the run succeeds.
See the [command-line guide](docs/cli.md) for formats and failure behavior.

## Current status

This project is in alpha. Rust can execute selected RDF/RDFS inference rules;
All distributions include the command-line tool. Full RDFS 1.2
reasoning is in development, followed by OWL-RL, general Datalog and SHACL 1.2.

[Alpha capabilities](docs/alpha-scope.md) explains what works today and how to use
it. [Conformance and testing](docs/conformance.md) explains the test results,
their limits and the work still needed for complete standards support.

## Guides

- [Install](docs/install.md) — uv, pip, pipx, Homebrew, standalone downloads, Cargo and npm.
- [Command line](docs/cli.md)
- [Alpha capabilities](docs/alpha-scope.md)
- [Conformance and testing](docs/conformance.md)
- [Inherited semantic test matrix](docs/rdfs-inherited.md)
- [RDF/RDFS profiles](docs/rdfs-subclass.md)
- [Source preparation](docs/rdfs-source.md)
- [Target context](docs/rdfs-context.md)
- [Proposition construction](docs/rdfs-targets.md)
- [Checked entailment decisions](docs/rdfs-ground.md)
- [RDFS decisions with schema](docs/rdfs-schema.md)
- [SHACL 1.2 controller](docs/shacl12.md)
- [Alpha publication](docs/publication.md)
- [Kernel architecture and graph scope](docs/adr/0001-datalog-kernel-storage-and-graph-scope.md)

## Contributing

See [Contributing](CONTRIBUTING.md) for development setup, documentation builds
and the pull request workflow.

## License

Licensed under either the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
or the MIT license ([LICENSE-MIT](LICENSE-MIT)), at your option.
