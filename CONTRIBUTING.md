---
title: Contributing to inference-engine
permalink: /CONTRIBUTING/
nav_order: 12
grapharch:
  subject: urn:inference-engine:docs:contributing
---
# Contributing to inference-engine

## Development setup

Install the Rust version pinned in `rust-toolchain.toml`. Formatting uses the
separate nightly pin in `rustfmt-toolchain`. The Python and Node.js bindings are
workspace members and use the same native Rust implementation.

Write a failing regression before fixing a problem. Keep semantic definitions in
the shared structural-model and `rdf-reasoning` crates, and preserve explicit
errors for unsupported profiles, failed native bindings and exhausted budgets.
Graph-sized inputs must stream through asynchronous storage adapters.

Run the relevant checks before opening a pull request:

```sh
cargo test --locked
./scripts/fmt.sh --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
python3 scripts/test-release.py
python3 scripts/test-workflow.py
```

Changes to the disk-backed adapter also require
`cargo test --locked --features oxigraph-disk-tests --test schema_free_ground_disk`.
Commit hooks enforce formatting and Clippy for Rust changes. Use signed commits
with a scoped conventional message, such as `docs(site): describe an adapter`.
Submit changes through a pull request; do not push directly to `main`.

## Documentation website

[GraphArch](https://ekgf.org/grapharch/) builds the public website from the Markdown files:

- `docs/home/` has the landing page, `index.md`, and the pages that get a tab in the header.
- `docs/guides/` has the guides for users. They explain one task each, in plain words.
- `docs/*.md` is the reference. Pages for the Rust library have `parent: Rust library`.
- `README.md` is the start of the documentation, and the page on GitHub and the registries.

Public pages declare their title, route, navigation order and stable document identity in
Markdown front matter. Internal agent instructions and test fixtures are not selected as pages.

`tests/guide_examples.rs` runs the commands in the guides and compares the results with the
page. Its first lines say how to mark up an example. Add a test there for a new guide.

With the latest GraphArch installed, build and verify the actual publication:

```sh
grapharch build --offline --strict . --output output/grapharch
python3 -m unittest discover -s tests -p test_grapharch_publication.py
```

Generated output stays under `output/grapharch/` and is not committed. The
documentation workflow builds and checks pull requests. Only verified pushes to
`main` upload `output/grapharch/site/` and deploy it to GitHub Pages. The retained
graph and publication artifacts remain available on the workflow run for review.
The package publication pipeline remains separate.

## Scope and releases

Document measured capabilities and exclusions. Full RDFS 1.2 entailment is in
development; finite authored fixtures do not establish complete conformance.
[OWL 2 RL](docs/owl2-rl.md) says exactly what is claimed for its rules. General Datalog and
SHACL 1.2 reasoning follow.

Cargo controls the version shared by Rust, Python and npm. All three
registries publish from the tested revision through the existing main workflow.
See [Publication](docs/publication.md) for artifact retention and recovery.

## Shared foundation migration

The engine consumes shared numeric clause definitions from `rdf-reasoning` and
strict lexical/value operations directly from `xsd-datatypes`.
OWL real/rational membership remains policy in that crate. Updating the library
does not enable additional datatype maps or rules in the engine.

`CompiledProfile::program` now uses the Datalog IR with explicit aggregate
bindings, computation, mode and grouping. Consumers constructing aggregate
programs must migrate the former `result_var`, `aggregator`, `input_var` and
`group_by` fields; see `tests/datalog_contracts.rs` for a checked transport example.
Termination evidence uses law 6 and must be recomputed from the program rather
than reusing evidence from an older law. This representation support does not
enable arbitrary Datalog execution.

`Rdfs12SchemaEntailment::check_consistency` requires `LiteralTermAccess` alongside
IRI/structural access and takes an aggregate lexical-byte budget as its third
argument. Callers handle the `Inconsistent` outcome and the report's
`literal_occurrences` and `lexical_bytes` fields. Source/dictionary/payload views
must stay immutable throughout the attempt. See
[default-map source consistency](docs/adr/0005-default-map-source-consistency.md)
for the model and failure contract.
