//! The choice of `--record-paths`.
use clap::ValueEnum;

/// How the output records the local path of an input file. Without a choice it
/// records none, because shared output would reveal user and folder names.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(in crate::cli) enum PathRecording {
    /// The canonical path, as a `file:` IRI.
    Full,
    /// The SHA-256 of the canonical path, which hides it from casual readers only.
    Hash,
}
