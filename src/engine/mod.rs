//! The complete engine: the store that spills to disk, the evaluation of the rules, and the
//! findings (ADR 0024).
//!
//! It knows no command line, no file format and no metadata of a run. A caller says with
//! `Settings` what the run needs, and takes the facts with a `Delivery`.
pub(crate) mod choice;
mod closure;
pub(crate) mod combined;
mod contradictions;
pub(crate) mod datatypes;
pub(crate) mod delivery;
mod evaluation;
mod failure;
pub(crate) mod finding;
pub(crate) mod findings;
pub(crate) mod id;
mod limit;
pub(crate) mod named_term;
pub(crate) mod rdf;
mod settings;
mod short;
pub(crate) mod source;
pub(crate) mod spelled;
pub(crate) mod store;
mod terms;
pub(crate) mod unused;
pub(crate) mod work;
pub(crate) use closure::ClosureNotes;
pub(crate) use contradictions::{Announce, Words};
pub(crate) use delivery::Delivery;
pub(crate) use evaluation::{Evaluation, Limits, Program, Rules};
pub(crate) use limit::Limit;
pub(crate) use settings::Settings;
pub(crate) use short::Short;
