use super::{PatternError, PatternProblem, flags::Flags, translate::Translation};
use regex::{Regex, RegexBuilder};

/// The values of `sh:pattern` and `sh:flags`, ready to match.
///
/// The time that a match takes grows linearly with the text. The syntax is that of XPath, so
/// `\w` has no underscore, and a pattern matches anywhere in the text unless `^` and `$` say
/// otherwise.
#[derive(Clone, Debug)]
pub struct TextPattern {
    pattern: Box<str>,
    flags: Box<str>,
    /// Whether every character stands for itself, also in a replacement.
    pub(super) quoted: bool,
    pub(super) compiled: Regex,
}
impl TextPattern {
    /// Read a pattern with its flags, which are empty if there are none.
    ///
    /// # Errors
    /// The pattern does not follow the syntax of XPath, has a back-reference or a Unicode
    /// block, or is too large. A flag does not exist.
    pub fn try_new(pattern: &str, flags: &str) -> Result<Self, PatternError> {
        Self::compile(pattern, flags, false)
    }
    /// The same for a pattern that also replaces, so that its groups remember their text.
    pub(crate) fn capturing(pattern: &str, flags: &str) -> Result<Self, PatternError> {
        Self::compile(pattern, flags, true)
    }
    fn compile(pattern: &str, flags: &str, capturing: bool) -> Result<Self, PatternError> {
        let parsed = Flags {
            capturing,
            ..Flags::parse(flags)?
        };
        let translated = if parsed.quoted {
            regex::escape(pattern)
        } else {
            Translation::of(pattern, &parsed)?
        };
        let compiled = RegexBuilder::new(&translated)
            .case_insensitive(parsed.ignore_case)
            .multi_line(parsed.lines && !parsed.quoted)
            .build()
            .map_err(|error| PatternError::whole(PatternProblem::Refused(Self::reason(&error))))?;
        Ok(Self {
            pattern: pattern.into(),
            flags: flags.into(),
            quoted: parsed.quoted,
            compiled,
        })
    }
    /// The last line of the message, as the others show the translated pattern.
    fn reason(error: &regex::Error) -> String {
        let text = error.to_string();
        let last = text.lines().last().unwrap_or_default();
        last.trim_start_matches("error: ").to_owned()
    }
    /// Whether any part of the text matches.
    #[must_use]
    pub fn matches(&self, text: &str) -> bool {
        self.compiled.is_match(text)
    }
    /// The pattern as it was written.
    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }
    /// The flags as they were written.
    #[must_use]
    pub fn flags(&self) -> &str {
        &self.flags
    }
}
impl PartialEq for TextPattern {
    fn eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern && self.flags == other.flags
    }
}
impl Eq for TextPattern {}
