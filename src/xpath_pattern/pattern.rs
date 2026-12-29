use super::{
    MatchError, PatternError, PatternOptions,
    flags::Flags,
    matcher::Matcher,
    translate::{Target, Translation},
};

/// A regular expression of XPath with its flags, ready to match.
///
/// It matches anywhere in the text unless `^` and `$` say otherwise.
#[derive(Clone, Debug)]
pub struct XPathPattern {
    pattern: Box<str>,
    flags: Box<str>,
    /// Whether every character stands for itself, also in a replacement.
    pub(super) quoted: bool,
    pub(super) groups: usize,
    pub(super) matcher: Matcher,
}
impl XPathPattern {
    /// Read a pattern with its flags, which are empty if there are none. [`PatternOptions`] has
    /// other ways to read it.
    ///
    /// # Errors
    /// The pattern or a flag does not follow the syntax of XPath 3.1, the pattern is too large,
    /// or it has a back-reference and the feature `xpath-back-references` is off.
    pub fn try_new(pattern: &str, flags: &str) -> Result<Self, PatternError> {
        PatternOptions::new().read(pattern, flags)
    }
    pub(super) fn read(
        pattern: &str,
        flags: &str,
        options: PatternOptions,
    ) -> Result<Self, PatternError> {
        let parsed = Flags::parse(flags, options.edition)?;
        let translated = Translation::of(pattern, &parsed, options, Target::Linear)?;
        let matcher = if !translated.refers_back {
            let exact = translated.starts_lines;
            let exact = exact.then(|| Translation::of(pattern, &parsed, options, Target::Exact));
            Matcher::linear(&translated, exact.transpose()?.as_ref())?
        } else if options.linear {
            return Err(PatternError::BackReference);
        } else {
            #[cfg(not(feature = "xpath-back-references"))]
            return Err(PatternError::BackReference);
            #[cfg(feature = "xpath-back-references")]
            {
                let exact = Translation::of(pattern, &parsed, options, Target::Backtracking)?;
                Matcher::backtracking(&exact.output, parsed.ignore_case)?
            }
        };
        Ok(Self {
            pattern: pattern.into(),
            flags: flags.into(),
            quoted: parsed.quoted,
            groups: translated.groups(),
            matcher,
        })
    }
    /// Whether any part of the text matches.
    ///
    /// # Errors
    /// The pattern has a back-reference and takes too many steps on this text.
    pub fn matches(&self, text: &str) -> Result<bool, MatchError> {
        self.matcher.matches(text)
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
