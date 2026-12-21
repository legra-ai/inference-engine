//! Scratch storage: compressed sorted runs in memory, and on disk when memory is
//! short.
mod axioms;
mod batch;
mod budget;
mod derive;
mod dictionary;
mod disk;
mod emit;
mod findings;
mod graph;
mod key;
mod lexicon;
mod limits;
mod literals;
mod load;
mod pattern;
mod relation;
mod run;
mod service;
mod storage;
mod tasks;
mod term;
#[cfg(test)]
mod tests;
mod texts;
mod tiers;
mod volume;
mod writer;
pub(super) use batch::Batch;
pub(super) use budget::Budget;
pub(super) use derive::Derivation;
pub(super) use graph::{AsView, Base, Graph};
pub(super) use literals::Typing;
pub(super) use pattern::PatternCursor;
pub(super) use relation::View;
pub(super) use service::{Handle, Service};
use storage::Env;
pub(super) use term::{EncodedTerm, LiteralTerm, TermLimits};
