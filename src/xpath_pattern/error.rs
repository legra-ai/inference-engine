use std::{error::Error, fmt};

/// Why a text cannot be used as a pattern.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PatternError {
    /// It does not follow the syntax of XPath.
    Invalid(InvalidPattern),
    /// It follows the syntax, but takes more memory than a pattern may have.
    TooLarge,
    /// It follows the syntax, but has a back-reference, which these options or features leave out.
    BackReference,
}
impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(invalid) => invalid.fmt(f),
            Self::TooLarge => f.write_str("the pattern is too large"),
            Self::BackReference => {
                f.write_str("a back-reference is not supported, as its running time has no bound")
            }
        }
    }
}
impl Error for PatternError {}
impl From<InvalidPattern> for PatternError {
    fn from(invalid: InvalidPattern) -> Self {
        Self::Invalid(invalid)
    }
}

/// What is wrong with a pattern or its flags, and where.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvalidPattern {
    problem: PatternProblem,
    /// How many characters precede the problem. A flag has no place.
    at: Option<usize>,
}
impl InvalidPattern {
    pub(super) const fn new(problem: PatternProblem, at: usize) -> Self {
        Self {
            problem,
            at: Some(at),
        }
    }
    pub(super) const fn flag(flag: char) -> Self {
        Self {
            problem: PatternProblem::UnknownFlag(flag),
            at: None,
        }
    }
    /// What it is.
    #[must_use]
    pub const fn problem(&self) -> &PatternProblem {
        &self.problem
    }
    /// How many characters of the pattern precede it. `None` for a flag.
    #[must_use]
    pub const fn at(&self) -> Option<usize> {
        self.at
    }
}
impl fmt::Display for InvalidPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.problem.fmt(f)?;
        self.at
            .map_or(Ok(()), |at| write!(f, " (character {})", at + 1))
    }
}
impl Error for InvalidPattern {}

/// A way in which a text does not follow the syntax of XPath.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PatternProblem {
    /// A flag that XPath does not have.
    UnknownFlag(char),
    /// `(?` with anything but `:` after it, such as a look-ahead or a flag.
    GroupExtension,
    /// A `(` without its `)`.
    OpenGroup,
    /// `)`, `]` or `}` without a start.
    Unopened(char),
    /// `?`, `*`, `+` or `{` after nothing that can be repeated, such as another one of them.
    NothingToRepeat,
    /// A brace that starts no `{n}`, `{n,}` or `{n,m}`, or has the larger number first.
    Quantity,
    /// `\N` for a group that does not exist or is not complete yet.
    NoSuchGroup,
    /// A backslash before a character that has no meaning with one.
    UnknownEscape(char),
    /// `\p` or `\P` without the name of a Unicode category in braces.
    UnknownCategory(String),
    /// `\p{Is...}` with a name that no Unicode block has.
    UnknownBlock(String),
    /// `[` inside a class, other than for a subtraction at its end.
    ClassInClass,
    /// A class without a character.
    EmptyClass,
    /// A hyphen in a class with something else than a larger character after it.
    Range,
    /// Subtractions within subtractions, deeper than anybody writes them.
    TooDeep,
    /// The pattern ends inside a class, or after a backslash.
    Unfinished,
}
impl fmt::Display for PatternProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag(flag) => write!(f, "{flag:?} is no flag of XPath"),
            Self::GroupExtension => f.write_str(
                "XPath regular expressions have no groups with (? except (?:...); \
                 the flag i ignores case",
            ),
            Self::OpenGroup => f.write_str("a group is not closed"),
            Self::Unopened(end) => {
                write!(f, "a {end} closes nothing; as a character it is \\{end}")
            }
            Self::NothingToRepeat => f.write_str("there is nothing to repeat"),
            Self::Quantity => f.write_str("a { starts no quantity such as {2} or {2,5}"),
            Self::NoSuchGroup => f.write_str("a back-reference has no complete group before it"),
            Self::UnknownEscape(character) => {
                write!(f, "XPath regular expressions have no \\{character}")
            }
            Self::UnknownCategory(name) => write!(f, "{name:?} is no Unicode category"),
            Self::UnknownBlock(name) => write!(f, "{name:?} is no Unicode block"),
            Self::ClassInClass => f.write_str("a [ inside a character class needs a backslash"),
            Self::EmptyClass => f.write_str("a character class is empty"),
            Self::Range => f.write_str(
                "a hyphen in a character class makes no range; as a character it is \\-",
            ),
            Self::TooDeep => f.write_str("character classes are nested too deeply"),
            Self::Unfinished => f.write_str("the pattern ends too early"),
        }
    }
}

/// Why nobody can say whether a text matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MatchError {
    /// A pattern with a back-reference took too many steps.
    TooManySteps,
}
impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the pattern has a back-reference and takes too many steps on this text")
    }
}
impl Error for MatchError {}

/// Why matches cannot be replaced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ReplaceError {
    /// The pattern matches the empty text, which XPath does not allow here.
    MatchesNothing,
    /// The replacement has a `$` without a number, or a `\` before something else than `\` or `$`.
    Replacement,
    /// A match failed.
    Match(MatchError),
}
impl fmt::Display for ReplaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MatchesNothing => f.write_str("the pattern matches the empty text"),
            Self::Replacement => f.write_str(
                "the replacement needs a number after $, and \\$ or \\\\ for the characters",
            ),
            Self::Match(error) => error.fmt(f),
        }
    }
}
impl Error for ReplaceError {}
impl From<MatchError> for ReplaceError {
    fn from(error: MatchError) -> Self {
        Self::Match(error)
    }
}
