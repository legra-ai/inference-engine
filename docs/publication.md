---
title: Publication
permalink: /publication/
nav_order: 20
grapharch:
  subject: urn:inference-engine:docs:publication
---
# Publication

This page is for maintainers. It explains how a release of inference-engine is made and published on
crates.io, PyPI, npm, GitHub and Homebrew.

## Version numbers

All packages have the same version, from the workspace in `Cargo.toml`. A commit hook copies it to the
npm files, and Python reads it from Cargo.

Each release raises the last number, also for new features and breaking changes. Only the owner decides
to raise the first or the second number.

## How a release is made

`.github/workflows/ci.yml` does everything, after a merge to `main`:

1. It prepares the new version as a commit. All later steps use exactly that commit.
2. It builds the packages for Linux x64 and arm64, macOS arm64 and Windows x64.
3. It installs each package in a clean place outside the repository, and tests it there.
4. It publishes only if every test on every platform passed.

A pull request runs the builds and tests, but never publishes.

The tests take the most time, so several machines divide them. `scripts/shard-tests.py` lets Cargo build
the test programs, and gives each program to exactly one machine. `scripts/test-weights.json` has the
seconds of the slow programs, so that every machine gets about the same work. A program that is not in
that file also runs. The job `verify` succeeds only if every part ran and succeeded.

| Package | Needs |
| --- | --- |
| Python on Linux | manylinux 2.28, Python 3.11 or later |
| npm on Linux | The glibc of Ubuntu 24.04, Node.js 22 or later. Linux with musl does not work. |

If the compiled part is missing, the Python and npm packages stop with an error. Every package has both
licenses.

## Set up the accounts

- **GitHub**: `main` is the default branch. Require squash merges, signed commits, a review by the owner,
  and the checks `prepare`, `test` and `Conventional Commit`. Turn on dependency alerts, security updates
  and daily Dependabot updates.
- **Secrets**: give this repository access to the organization secrets `CRATES_IO_TOKEN`,
  `RELEASE_WRITER_APP_ID`, `RELEASE_WRITER_APP_KEY`, `RELEASE_MERGER_APP_ID` and `RELEASE_MERGER_APP_KEY`.
  Never put their values in the code, and do not make a second app that writes releases.
- **PyPI**: add a trusted GitHub publisher for the project `inference-engine`: owner `legra-ai`,
  repository `inference-engine`, workflow `ci.yml`, environment `pypi`.
- **npm**: add a trusted GitHub publisher for the package `inference-engine` with the same values, and
  allow it to publish. If npm wants a first version from a logged-in user, publish the tested package file
  with `--tag latest`. Then set up the trusted publisher, and let the workflow finish that release. Do not
  add a second workflow that publishes.

A new, empty repository needs a first commit on `main` before a pull request is possible. Ask the owner
for permission to make it. This page does not give it.

## When a release stops halfway

Run the same workflow again at the tag of that release, before you make a new one.

This is safe, because the workflow first stores all tested packages in `release-packages.zip` on the GitHub
release: the files for npm, Python and the standalone downloads, the Homebrew formula, and their checksums.
A new run takes the packages from there and does not build them again. It compares what is already published
with the stored files, and only uploads what is missing. If a published file is different, it stops with an
error.

- Never replace `release-packages.zip`, and never publish a rebuilt package in its place.
- The GitHub release stays a draft until crates.io, PyPI and npm all have the right files.
- For crates.io, the check is that the published crate was made from the right commit. For PyPI and npm, it
  compares the files.
