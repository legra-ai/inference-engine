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

Before you fix a problem, write a test that fails because of it. Rules and terms of the standards belong
in `rdf-reasoning` and the `*-structural-model` crates, not here. If something is not supported, does
not load or reaches a limit, return an error that says so. Read graphs as a stream: they may not fit
in memory.

Run the relevant checks before opening a pull request:

```sh
cargo test --locked
./scripts/fmt.sh --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
python3 scripts/test-release.py
python3 scripts/test-workflow.py
python3 scripts/test-shard-tests.py
```

If you change how the engine reads from disk, also run
`cargo test --locked --features oxigraph-disk-tests --test schema_free_ground_disk`.
A commit hook checks the formatting and runs Clippy. Sign your commits, and write messages such as
`docs(site): describe an adapter`. Open a pull request, and do not push to `main`.

## Documentation website

[GraphArch](https://ekgf.org/grapharch/) builds the public website from the Markdown files:

- `docs/home/` has the landing page, `index.md`, and the pages that get a tab in the header.
- `docs/guides/` has the guides for users. They explain one task each, in plain words.
- `docs/*.md` is the reference. Pages for the Rust library have `parent: Rust library`.
- `README.md` is the start of the documentation, and the page on GitHub and the registries.

The top of each page has its title, address and place in the menu. Test data and instructions for agents
are not pages.

`tests/guide_examples.rs` runs the commands in the guides and compares the results with the
page. Its first lines say how to mark up an example. Add a test there for a new guide.

Install the latest GraphArch, then build and check the site:

```sh
grapharch build --offline --strict . --output output/grapharch
python3 -m unittest discover -s tests -p test_grapharch_publication.py
```

The site is built in `output/grapharch/`, which is not committed. GitHub builds and checks it for each pull
request, and publishes it after a merge to `main`. You can download the built site from the workflow run.
Packages are published by another workflow.

## What to say in the documentation

Say what works, what does not, and what is tested. Passing a set of tests does not prove that all of a
standard works, so do not say that it does. Write in plain words: say what happens and what the reader
can do.

## Releases

Rust, Python and npm always have the same version, which comes from `Cargo.toml`. A merge to `main`
makes a release. See [Publication](docs/publication.md).

## Shared crates

The rules for datatypes come from `rdf-reasoning`, and the code that reads and compares values from
`xsd-datatypes`. A new version of these does not turn on new datatypes or rules by itself.
