//! `sh:pattern`: regular expressions in the syntax of XPath, as SPARQL `REGEX` has them.
mod class;
mod error;
mod flags;
mod names;
mod replace;
#[cfg(test)]
mod tests;
mod text_pattern;
mod translate;

pub use error::{PatternError, PatternProblem};
pub use text_pattern::TextPattern;
