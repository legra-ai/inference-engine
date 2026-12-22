//! Where a local input file is, and how much of that the output records.
mod local;
mod location;
mod recording;
pub(in crate::cli) use local::LocalPath;
pub(super) use location::RecordedLocation;
pub(in crate::cli) use recording::PathRecording;
