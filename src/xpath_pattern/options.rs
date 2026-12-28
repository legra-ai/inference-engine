use super::{PatternError, XPathPattern};

/// Whose meaning the dot and the flag `q` have. The rest of the syntax is always that of 3.1.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Edition {
    /// XPath 2.0, to which SPARQL 1.1 refers: a dot leaves out the line feed, and there is no `q`.
    V20,
    /// XPath 3.1, to which SPARQL 1.2 refers: a dot also leaves out the carriage return.
    #[default]
    V31,
}

/// How to read a pattern.
#[derive(Clone, Copy, Debug, Default)]
pub struct PatternOptions {
    pub(super) edition: Edition,
    pub(super) harmless_deviations: bool,
    pub(super) linear: bool,
}
impl PatternOptions {
    /// XPath 3.1 to the letter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// The edition for what changed between them.
    #[must_use]
    pub const fn edition(mut self, edition: Edition) -> Self {
        self.edition = edition;
        self
    }
    /// Accept what XPath does not have, but what can mean nothing else: a backslash before
    /// punctuation that needs none, such as `\/` or `\@`, and a `]` or `}` that closes nothing.
    #[must_use]
    pub const fn allow_harmless_deviations(mut self) -> Self {
        self.harmless_deviations = true;
        self
    }
    /// Refuse back-references, so that a match never fails.
    #[must_use]
    pub const fn only_linear(mut self) -> Self {
        self.linear = true;
        self
    }
    /// Read a pattern with its flags, which are empty if there are none.
    ///
    /// # Errors
    /// The pattern or a flag does not follow the syntax, the pattern is too large, or it has a
    /// back-reference that is not wanted or needs the feature `xpath-back-references`.
    pub fn read(self, pattern: &str, flags: &str) -> Result<XPathPattern, PatternError> {
        XPathPattern::read(pattern, flags, self)
    }
}
