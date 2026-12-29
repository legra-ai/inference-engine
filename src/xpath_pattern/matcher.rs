#[cfg(feature = "xpath-back-references")]
use super::letters::Letters;
use super::{MatchError, PatternError, translate::Translation};
use regex_automata::{
    Input,
    meta::{Config, Regex},
    util::{captures::Captures, iter::Searcher},
};
use std::borrow::Cow;

/// The memory that a compiled pattern may have, in bytes.
const MOST: usize = 10 << 20;

/// A translated pattern, ready to match.
#[derive(Clone, Debug)]
pub(super) enum Matcher {
    Linear(Linear),
    /// It tries one way after the other, as only that can compare with an earlier match.
    #[cfg(feature = "xpath-back-references")]
    Backtracking(Box<fancy_regex::Regex>),
}

/// The time that it takes grows linearly with the text.
#[derive(Clone, Debug)]
pub(super) struct Linear {
    pattern: Regex,
    /// If it has a `^` for lines, the slower pattern that starts none at the end of the text.
    exact: Option<Regex>,
    /// Whether it has a `^` or `$` for lines.
    has_lines: bool,
}
impl Linear {
    fn compiled(translated: &Translation<'_>) -> Result<Regex, PatternError> {
        let config = Config::new().nfa_size_limit(Some(MOST));
        // The syntax was checked before, so nothing but the size can be wrong.
        let compiled = Regex::builder().configure(config).build(&translated.output);
        compiled.map_err(|_| PatternError::TooLarge)
    }
    /// The text as the pattern needs it. No line starts or ends after a line end that ends the text.
    /// So another byte follows it, which is in no character and takes no part in a match.
    fn followed<'t>(&self, text: &'t str) -> Cow<'t, [u8]> {
        if self.has_lines && text.ends_with('\n') {
            Cow::Owned([text.as_bytes(), b"\xFF"].concat())
        } else {
            Cow::Borrowed(text.as_bytes())
        }
    }
    /// The exact pattern, if a byte follows the text.
    fn exact(&self, input: &Input<'_>) -> Option<&Regex> {
        let has_byte = input.end() < input.haystack().len();
        self.exact.as_ref().filter(|_| has_byte)
    }
    /// The next match. The fast pattern can also start a line at the end of the text, and such a
    /// match ends there. Any other is right, and nothing starts before it. So the exact pattern
    /// only looks again from the start of a match that ends the text.
    fn search(&self, input: &Input<'_>, found: &mut Captures) {
        self.pattern.search_captures(input, found);
        let last = found.get_match().filter(|one| one.end() == input.end());
        if let (Some(exact), Some(last)) = (self.exact(input), last) {
            exact.search_captures(&input.clone().range(last.start()..input.end()), found);
        }
    }
    fn matches(&self, text: &str) -> bool {
        let followed = self.followed(text);
        let input = Input::new(followed.as_ref()).range(..text.len());
        // Any match will do, so the search stops at the first place where one ends.
        let Some(first) = self.pattern.search_half(&input.clone().earliest(true)) else {
            return false;
        };
        if first.offset() < input.end() || self.exact(&input).is_none() {
            return true;
        }
        let mut found = Captures::matches(self.pattern.group_info().clone());
        self.search(&input, &mut found);
        found.is_match()
    }
    fn each(&self, text: &str, mut take: impl FnMut(Found)) {
        let followed = self.followed(text);
        let mut found = self.pattern.create_captures();
        let mut searcher = Searcher::new(Input::new(followed.as_ref()).range(..text.len()));
        let mut next = |found: &mut Captures| {
            let next = searcher.advance(|input| {
                self.search(input, found);
                Ok(found.get_match())
            });
            next.is_some()
        };
        while next(&mut found) {
            let groups = found.iter();
            take(
                groups
                    .map(|group| group.map(|group| group.range()))
                    .collect(),
            );
        }
    }
}

/// The places of a match and of its groups.
// bounded: the groups of one pattern.
pub(super) type Found = Vec<Option<std::ops::Range<usize>>>;

impl Matcher {
    pub fn linear(
        translated: &Translation<'_>,
        exact: Option<&Translation<'_>>,
    ) -> Result<Self, PatternError> {
        Ok(Self::Linear(Linear {
            pattern: Linear::compiled(translated)?,
            exact: exact.map(Linear::compiled).transpose()?,
            has_lines: translated.has_lines,
        }))
    }
    #[cfg(feature = "xpath-back-references")]
    pub fn backtracking(translated: &str, ignore_case: bool) -> Result<Self, PatternError> {
        let fold: Option<fn(char) -> char> = ignore_case.then_some(Letters::folded);
        let compiled = fancy_regex::RegexBuilder::new(translated)
            .backref_fold(fold)
            .build();
        compiled
            .map(|compiled| Self::Backtracking(Box::new(compiled)))
            .map_err(|_| PatternError::TooLarge)
    }
    pub fn matches(&self, text: &str) -> Result<bool, MatchError> {
        match self {
            Self::Linear(linear) => Ok(linear.matches(text)),
            #[cfg(feature = "xpath-back-references")]
            Self::Backtracking(pattern) => {
                pattern.is_match(text).map_err(|_| MatchError::TooManySteps)
            }
        }
    }
    /// Every match, from the first to the last.
    pub fn each(&self, text: &str, take: impl FnMut(Found)) -> Result<(), MatchError> {
        match self {
            Self::Linear(linear) => linear.each(text, take),
            #[cfg(feature = "xpath-back-references")]
            Self::Backtracking(pattern) => {
                let mut take = take;
                for found in pattern.captures_iter(text) {
                    let found = found.map_err(|_| MatchError::TooManySteps)?;
                    take(
                        found
                            .iter()
                            .map(|group| group.map(|group| group.range()))
                            .collect(),
                    );
                }
            }
        }
        Ok(())
    }
}
