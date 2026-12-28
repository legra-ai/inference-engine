use super::{Import, RuleLabel, WellFormednessError};
use crate::sparql_syntax::{Position, SyntaxError};
use serde::Serialize;
use std::{error::Error, fmt};

/// Why a text is no rule set.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub enum ParseError {
    /// It does not follow the grammar.
    Syntax(SyntaxError),
    /// It has more rules than the limit.
    TooManyRules {
        /// Where the first rule too many starts.
        position: Position,
        /// The most that is allowed.
        limit: usize,
    },
    /// The body of a rule has more elements than the limit.
    BodyTooLong {
        /// Where the first element too many stands.
        position: Position,
        /// The most that is allowed.
        limit: usize,
    },
}
impl ParseError {
    /// Where in the text it is.
    #[must_use]
    pub const fn position(&self) -> Position {
        match self {
            Self::Syntax(error) => error.position(),
            Self::TooManyRules { position, .. } | Self::BodyTooLong { position, .. } => *position,
        }
    }
}
impl From<SyntaxError> for ParseError {
    fn from(error: SyntaxError) -> Self {
        Self::Syntax(error)
    }
}
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => error.fmt(f),
            Self::TooManyRules { position, limit } => {
                write!(f, "{position}: the rule set has more than {limit} rules")
            }
            Self::BodyTooLong { position, limit } => {
                write!(
                    f,
                    "{position}: the body of this rule has more than {limit} elements"
                )
            }
        }
    }
}
impl Error for ParseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Syntax(error) => Some(error),
            _ => None,
        }
    }
}

/// Why a rule set that could be read cannot be used.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub enum CheckError {
    /// It imports another rule set, which is not supported yet.
    Import(Import),
    /// A rule is not well-formed.
    WellFormedness(Box<WellFormednessError>),
    /// The rules have no order.
    Unstratifiable(UnstratifiableRules),
    /// Finding out which rules depend on each other takes more comparisons than the
    /// limit.
    TooManyComparisons {
        /// The most that is allowed.
        limit: usize,
    },
}
impl From<WellFormednessError> for CheckError {
    fn from(error: WellFormednessError) -> Self {
        Self::WellFormedness(Box::new(error))
    }
}
impl From<UnstratifiableRules> for CheckError {
    fn from(error: UnstratifiableRules) -> Self {
        Self::Unstratifiable(error)
    }
}
impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Import(import) => write!(
                f,
                "{}: IMPORTS <{}> is not supported yet; copy its rules into this rule set",
                import.position,
                import.iri.as_str()
            ),
            Self::WellFormedness(error) => error.fmt(f),
            Self::Unstratifiable(error) => error.fmt(f),
            Self::TooManyComparisons { limit } => write!(
                f,
                "finding the dependencies between the rules needs more than {limit} comparisons"
            ),
        }
    }
}
impl Error for CheckError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::WellFormedness(error) => Some(error.as_ref()),
            Self::Unstratifiable(error) => Some(error),
            _ => None,
        }
    }
}

/// Rules that depend on each other in a circle, although one of them can only run
/// after another is complete.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UnstratifiableRules {
    /// The circle. Each rule reads what the next one concludes, and the last one what
    /// the first one concludes. The first can only run after the second is complete.
    // bounded: each rule of a rule set at most once.
    pub circle: Vec<RuleLabel>,
}
impl fmt::Display for UnstratifiableRules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 5;
        const REASON: &str = "because of a NOT, SET, GROUP, or a new blank node or triple term";
        let [first, others @ ..] = self.circle.as_slice() else {
            return f.write_str("the rules have no order");
        };
        if others.is_empty() {
            return write!(
                f,
                "{first} reads what it concludes itself, but has to wait until that is \
                 complete, {REASON}"
            );
        }
        write!(
            f,
            "{first} has to wait, {REASON}, until the next rule is complete, but these rules depend on each other in a circle: "
        )?;
        for (index, rule) in self.circle.iter().take(SHOWN).enumerate() {
            let separator = if index == 0 { "" } else { ", then " };
            write!(f, "{separator}{rule}")?;
        }
        match self.circle.len().saturating_sub(SHOWN) {
            0 => Ok(()),
            more => write!(f, ", and {more} more"),
        }
    }
}
impl Error for UnstratifiableRules {}
