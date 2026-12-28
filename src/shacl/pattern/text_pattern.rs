use super::PatternError;
use crate::xpath_pattern::{PatternOptions, XPathPattern};

/// The values of `sh:pattern` and `sh:flags`, ready to match.
///
/// The time that a match takes grows linearly with the text. The syntax is that of
/// [`xpath_pattern`](crate::xpath_pattern). People also write `\/`, `\@`, or a `]` or `}`
/// that closes nothing. XPath does not have those, but they can mean nothing else, so they are
/// accepted.
#[derive(Clone, Debug)]
pub struct TextPattern(XPathPattern);

impl TextPattern {
    /// Read a pattern with its flags, which are empty if there are none.
    ///
    /// # Errors
    /// The pattern does not follow the syntax of XPath, has a back-reference, or is too large.
    /// A flag does not exist.
    pub fn try_new(pattern: &str, flags: &str) -> Result<Self, PatternError> {
        let options = PatternOptions::new()
            .allow_harmless_deviations()
            .only_linear();
        options.read(pattern, flags).map(Self)
    }
    /// Whether any part of the text matches.
    #[must_use]
    pub fn matches(&self, text: &str) -> bool {
        let matches = self.0.matches(text);
        matches.expect("only a back-reference can take too many steps")
    }
    /// The text with each match replaced, as `fn:replace` of XPath has it: `$1` stands for
    /// the first group, and `\\$` for a dollar.
    ///
    /// `None` if the replacement is not valid, or the pattern matches the empty text.
    pub(crate) fn replace(&self, text: &str, replacement: &str) -> Option<String> {
        self.0.replace(text, replacement).ok()
    }
    /// The pattern as it was written.
    #[must_use]
    pub fn pattern(&self) -> &str {
        self.0.pattern()
    }
    /// The flags as they were written.
    #[must_use]
    pub fn flags(&self) -> &str {
        self.0.flags()
    }
}
impl PartialEq for TextPattern {
    fn eq(&self, other: &Self) -> bool {
        self.pattern() == other.pattern() && self.flags() == other.flags()
    }
}
impl Eq for TextPattern {}
