#[cfg(feature = "xpath-back-references")]
use super::letters::Letters;
use super::{MatchError, PatternError};
use regex_automata::{
    Input,
    meta::{Config, Regex},
    util::captures::Captures,
};
use std::borrow::Cow;

/// The memory that a compiled pattern may have, in bytes.
const MOST: usize = 10 << 20;

/// A translated pattern, ready to match.
#[derive(Clone, Debug)]
pub(super) enum Matcher {
    Linear {
        pattern: Regex,
        /// Whether it has a `$` that means the end of a line.
        ends_lines: bool,
    },
    /// It tries one way after the other, as only that can compare with an earlier match.
    #[cfg(feature = "xpath-back-references")]
    Backtracking(Box<fancy_regex::Regex>),
}

/// The places of a match and of its groups.
// bounded: the groups of one pattern.
pub(super) type Found = Vec<Option<std::ops::Range<usize>>>;

impl Matcher {
    pub fn linear(translated: &str, ends_lines: bool) -> Result<Self, PatternError> {
        let config = Config::new().nfa_size_limit(Some(MOST));
        // The syntax was checked before, so nothing but the size can be wrong.
        let compiled = Regex::builder().configure(config).build(translated);
        compiled
            .map(|pattern| Self::Linear {
                pattern,
                ends_lines,
            })
            .map_err(|_| PatternError::TooLarge)
    }
    /// The text for a pattern that looks for the end of a line. There is none after a line end
    /// that ends the text, so another character follows it. It takes no part in a match.
    fn followed(text: &str, ends_lines: bool) -> Cow<'_, str> {
        if ends_lines && text.ends_with('\n') {
            Cow::Owned([text, " "].concat())
        } else {
            Cow::Borrowed(text)
        }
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
            Self::Linear {
                pattern,
                ends_lines,
            } => {
                let followed = Self::followed(text, *ends_lines);
                Ok(pattern.is_match(Input::new(followed.as_ref()).range(..text.len())))
            }
            #[cfg(feature = "xpath-back-references")]
            Self::Backtracking(pattern) => {
                pattern.is_match(text).map_err(|_| MatchError::TooManySteps)
            }
        }
    }
    /// Every match, from the first to the last.
    pub fn each(&self, text: &str, mut take: impl FnMut(Found)) -> Result<(), MatchError> {
        match self {
            Self::Linear {
                pattern,
                ends_lines,
            } => {
                let followed = Self::followed(text, *ends_lines);
                let input = Input::new(followed.as_ref()).range(..text.len());
                let places = |found: Captures| {
                    let groups = found.iter();
                    groups
                        .map(|group| group.map(|group| group.range()))
                        .collect()
                };
                pattern.captures_iter(input).map(places).for_each(&mut take);
            }
            #[cfg(feature = "xpath-back-references")]
            Self::Backtracking(pattern) => {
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
