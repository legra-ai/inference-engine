//! What the command states about its own run, in the output after the facts.
//!
//! The vocabulary and identifiers are those of `triplify`, so the same file has
//! the same IRI in the output of both.
mod describe;
mod earlier;
mod file;
mod git;
mod input;
mod name;
mod naming;
mod personal;
mod place;
mod report;
mod shapes_report;
mod timestamp;
mod vocab;
mod write;
pub(super) use describe::{Metadata, Run};
pub(super) use earlier::EarlierRuns;
pub(super) use file::SourceFile;
pub(super) use input::{DocumentKind, Fingerprint, Input};
pub(super) use naming::DistributionName;
pub(super) use personal::{DatasetMarking, HomeFolder, PersonalData};
pub(super) use place::{LocalPath, PathRecording};
pub(super) use write::Described;
