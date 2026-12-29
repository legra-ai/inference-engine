# inference-engine

[![crates.io](https://img.shields.io/crates/v/inference-engine.svg)](https://crates.io/crates/inference-engine)
[![PyPI](https://img.shields.io/pypi/v/inference-engine.svg)](https://pypi.org/project/inference-engine/)
[![npm](https://img.shields.io/npm/v/inference-engine.svg)](https://www.npmjs.com/package/inference-engine)
[![CI](https://github.com/legra-ai/inference-engine/actions/workflows/ci.yml/badge.svg)](https://github.com/legra-ai/inference-engine/actions/workflows/ci.yml)
[![Documentation](https://img.shields.io/badge/docs-GraphArch-blue)](https://legra-ai.github.io/inference-engine/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

inference-engine reads RDF data, adds the facts that follow from it, and finds what is
wrong with it. Give it your suppliers, a company register and a sanctions list, and it can
tell you that a sanctioned person controls one of your suppliers, although
[none of the three says so](docs/guides/hidden-connection.md).

It is one command, for files and pipes, on macOS, Linux and Windows. It is also a
[Rust library](docs/library.md) for applications with their own storage.

- **[Get started](docs/home/get-started.md)** in five minutes.
- **[Guides](docs/guides/index.md)** explain inference and the common tasks.
- **[Rules](docs/guides/rule-examples.md)** and **[shapes](docs/guides/shape-examples.md)** to copy, each with its data and result.
- **[Install](docs/install.md)** with uv, pip, npm, Homebrew, Cargo or a plain download.

## Current status

The command finds [what follows under RDFS](docs/cli.md#the-rdfs-closure) and runs all 78 rules of
[OWL 2 RL](docs/owl2-rl.md). It combines [equal terms](docs/equal-terms.md)
(`owl:sameAs`) and reports contradictions. It also runs [your own
rules](docs/sparql-rl.md), written in SPARQL 1.2 RL, and [checks data against
shapes](docs/cli.md#check-data-against-shapes) in SHACL, with all of SHACL Core 1.0 and most of
the draft of 1.2. It runs [rules in SHACL](docs/cli.md#rules-in-shacl), as queries or as triple rules.
The rest of SHACL 1.2 follows.

## Reference

- [Command line](docs/cli.md) — every option, format and limit.
- [Current capabilities](docs/alpha-scope.md) — what works today and what does not.
- [Rule sets](docs/rdfs-subclass.md) — what is in each set of rules.
- [OWL 2 RL](docs/owl2-rl.md) — its 78 rules, what they do and do not find, and the W3C test results.
- [Rules of your own](docs/sparql-rl.md) — write them in SPARQL 1.2 RL, with conditions, calculations, groups and defaults.
- [Supported profiles](docs/profiles.md) — each part and version of a standard, and what is missing.
- [Conformance and testing](docs/conformance.md) — what is tested, and the results.
- [Rust library](docs/library.md) — use the engine in your own application.
- [Publication](docs/publication.md) — how releases are made.

## Contributing

See [Contributing](CONTRIBUTING.md) for development setup, documentation builds
and the pull request workflow.

## License

Licensed under either the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
or the MIT license ([LICENSE-MIT](LICENSE-MIT)), at your option.
