//! Scratch storage: compressed sorted runs in memory, and on disk when memory is
//! short.
mod axioms;
mod batch;
mod block;
mod budget;
mod derive;
#[cfg(test)]
mod derive_tests;
mod dictionary;
mod disk;
mod emit;
mod env;
mod handle;
mod key;
mod relation;
mod run;
mod schema;
mod sort;
mod term;
mod texts;
mod volume;
mod writer;
pub(super) use batch::Batch;
pub(super) use budget::Budget;
pub(super) use derive::Derivation;
use env::{Env, Times};
pub(super) use handle::{AsView, Handle, Service};
pub(super) use relation::{PatternCursor, View};
pub(super) use schema::{Pass, SchemaFirst};
pub(super) use term::EncodedTerm;
