//! `sh:pattern`: regular expressions in the syntax of XPath, as SPARQL `REGEX` has them.
#[cfg(test)]
mod tests;
mod text_pattern;

pub use crate::xpath_pattern::{InvalidPattern, PatternError, PatternProblem};
pub use text_pattern::TextPattern;
