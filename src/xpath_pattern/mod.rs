//! Regular expressions of XPath, as `REGEX` of SPARQL and `sh:pattern` of SHACL have them.
//!
//! The syntax is that of XPath and XQuery Functions and Operators 3.1, section 5.6.1, which
//! builds on XML Schema 1.1, part 2, appendix G. It looks like that of other languages, but the
//! same pattern can mean something else: `\w` has no underscore, `\s` has four characters, `$` is
//! only the end of the text, and `[a-z-[aeiou]]` has the consonants. A pattern that does not
//! follow the syntax is refused, and never given the meaning of another language.
//!
//! ```
//! use inference_engine::xpath_pattern::XPathPattern;
//!
//! let pattern = XPathPattern::try_new(r"^\p{Lu}[a-z-[aeiou]]+$", "")?;
//! assert!(pattern.matches("Xyz")?);
//! assert!(!pattern.matches("Xaz")?);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Time
//! The time of a match grows linearly with the text. Only a back-reference such as `\1` needs
//! another way of matching, which stops with an error after a fixed number of steps. It takes the
//! feature `xpath-back-references`.
//!
//! # One difference
//! With the flag `m`, XPath starts no line after a line end that ends the text. A `^` that comes
//! after a part that takes that line end matches there nevertheless, as in `a\n^`.
mod blocks;
mod class;
mod error;
mod flags;
mod letters;
mod matcher;
mod names;
mod options;
mod pattern;
mod replace;
mod source;
#[cfg(test)]
mod tests;
mod translate;

pub use error::{InvalidPattern, MatchError, PatternError, PatternProblem, ReplaceError};
pub use options::{Edition, PatternOptions};
pub use pattern::XPathPattern;
