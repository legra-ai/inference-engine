use std::{error::Error, fmt};

/// Why a text is no pattern that can be run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PatternProblem {
    /// A flag that is not one of `s`, `m`, `i`, `x` and `q`.
    UnknownFlag(char),
    /// `\1` and the like, which have no bounded running time.
    BackReference,
    /// `(?` with anything but `:` after it, such as a look-ahead or a flag.
    GroupExtension,
    /// A backslash before a character that needs none and has no meaning with one.
    UnknownEscape(char),
    /// `\p` or `\P` without the name of a Unicode category in braces.
    UnknownCategory(String),
    /// `\p{Is...}`: Unicode blocks are not supported.
    UnicodeBlock(String),
    /// A brace that starts no `{n}`, `{n,}` or `{n,m}`.
    Quantity,
    /// `[` inside a class, other than for a subtraction at its end.
    ClassInClass,
    /// The pattern ends inside a class, or after a backslash.
    Unfinished,
    /// A class without a character.
    EmptyClass,
    /// Subtractions within subtractions, deeper than anybody writes them.
    TooDeep,
    /// The regular expression engine refuses it, for example because it is too large.
    Refused(String),
}
impl fmt::Display for PatternProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag(flag) => {
                write!(f, "{flag:?} is no flag; the flags are s, m, i, x and q")
            }
            Self::BackReference => {
                f.write_str("a back-reference is not supported, as its running time has no bound")
            }
            Self::GroupExtension => f.write_str(
                "XPath regular expressions have no groups with (? except (?:...); \
                 sh:flags \"i\" ignores case",
            ),
            Self::UnknownEscape(character) => {
                write!(f, "XPath regular expressions have no \\{character}")
            }
            Self::UnknownCategory(name) => write!(f, "{name:?} is no Unicode category"),
            Self::UnicodeBlock(name) => write!(f, "the Unicode block {name} is not supported"),
            Self::Quantity => f.write_str("a { starts no quantity such as {2} or {2,5}"),
            Self::ClassInClass => f.write_str("a [ inside a character class needs a backslash"),
            Self::Unfinished => f.write_str("the pattern ends too early"),
            Self::EmptyClass => f.write_str("a character class is empty"),
            Self::TooDeep => f.write_str("character classes are nested too deeply"),
            Self::Refused(reason) => f.write_str(reason),
        }
    }
}

/// What is wrong with a pattern, and where.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PatternError {
    problem: PatternProblem,
    /// How many characters precede the problem, if it has a place.
    at: Option<usize>,
}
impl PatternError {
    pub(super) const fn new(problem: PatternProblem, at: usize) -> Self {
        Self {
            problem,
            at: Some(at),
        }
    }
    pub(super) const fn whole(problem: PatternProblem) -> Self {
        Self { problem, at: None }
    }
    /// What it is.
    #[must_use]
    pub const fn problem(&self) -> &PatternProblem {
        &self.problem
    }
}
impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.problem.fmt(f)?;
        self.at
            .map_or(Ok(()), |at| write!(f, " (character {})", at + 1))
    }
}
impl Error for PatternError {}
