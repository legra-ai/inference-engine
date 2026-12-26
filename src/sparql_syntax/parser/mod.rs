//! Recursive descent over tokens, with one token of lookahead.
//!
//! A language that has these parts calls the methods of `Parser` for them and
//! reads its own keywords with the word and punctuation methods.

mod aggregates;
mod annotations;
mod calls;
mod core;
mod declarations;
mod expressions;
mod literals;
mod paths;
#[cfg(feature = "engine")]
mod query;
mod terms;
mod triples;

pub(crate) use core::Parser;
