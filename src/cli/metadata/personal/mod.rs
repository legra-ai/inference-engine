//! Exact detection of personal data in the metadata that the run writes itself.
mod detector;
mod home;
mod kind;
mod marking;
mod sightings;
pub(in crate::cli) use detector::PersonalData;
pub(in crate::cli) use home::HomeFolder;
pub(super) use kind::PersonalKind;
pub(in crate::cli) use marking::DatasetMarking;
pub(super) use sightings::{Sighting, Sightings};
#[cfg(test)]
mod tests;
