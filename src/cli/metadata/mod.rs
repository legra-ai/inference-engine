//! What the command states about its own run, in the output after the facts.
//!
//! The vocabulary and identifiers are those of `triplify`, so the same file has
//! the same IRI in the output of both.
mod describe;
mod earlier;
mod input;
mod name;
mod report;
mod timestamp;
mod vocab;
pub(super) use describe::{Metadata, Run, Statements};
pub(super) use earlier::EarlierRuns;
pub(super) use input::{Fingerprint, Input};
pub(super) use report::Report;
