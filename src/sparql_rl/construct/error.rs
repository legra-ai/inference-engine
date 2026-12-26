use crate::sparql_rl::{ExecutionError, ParseError, WellFormednessError};
use crate::sparql_syntax::{Position, SyntaxError, Variable};
use serde::Serialize;
use std::{error::Error, fmt};

/// Why a `CONSTRUCT` query is no rule.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum ConstructError {
    /// It is no query, or longer than the limits.
    Parse(ParseError),
    /// It uses a part of SPARQL that this version does not have.
    Unsupported {
        /// Where that starts.
        position: Position,
        /// What it is.
        part: UnsupportedSparql,
    },
    /// A solution goes on without a value for a variable of a `BIND` or an aggregate, so what
    /// comes after it can depend on that.
    CanBeUnbound {
        /// Where the variable gets its value.
        position: Position,
        /// The variable.
        variable: Variable,
    },
    /// The query gives a value to a variable that has one before it starts.
    Prebound {
        /// Where it does that.
        position: Position,
        /// The variable.
        variable: Variable,
    },
    /// A sub-`SELECT` does not have the group key that it needs.
    GroupKeys {
        /// Where it starts.
        position: Position,
    },
    /// The result can depend on when the rule runs, which this version cannot decide as SHACL
    /// says.
    OrderMatters {
        /// Where the reason for that starts.
        position: Position,
        /// The reason.
        reason: OrderMatters,
    },
    /// A variable is used where it has no value.
    WellFormed(WellFormednessError),
    /// The engine cannot run the rule.
    Execution(ExecutionError),
}
/// What makes the result of a rule depend on when it runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub enum OrderMatters {
    /// It asks for the absence of facts that another rule can infer.
    NotExists,
    /// It has an aggregate of such facts.
    Aggregate,
    /// It makes new blank nodes or UUIDs each time.
    NewTerms,
}
impl fmt::Display for OrderMatters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotExists => "FILTER NOT EXISTS about facts that rules can infer",
            Self::Aggregate => "an aggregate of facts that rules can infer",
            Self::NewTerms => "a rule that makes new blank nodes or UUIDs",
        })
    }
}
impl ConstructError {
    pub(in crate::sparql_rl) const fn unsupported(
        position: Position,
        part: UnsupportedSparql,
    ) -> Self {
        Self::Unsupported { position, part }
    }
    /// Where in the query it is.
    #[must_use]
    pub fn position(&self) -> Position {
        match self {
            Self::Parse(error) => error.position(),
            Self::Unsupported { position, .. }
            | Self::CanBeUnbound { position, .. }
            | Self::Prebound { position, .. }
            | Self::GroupKeys { position }
            | Self::OrderMatters { position, .. } => *position,
            Self::WellFormed(error) => error.position,
            Self::Execution(error) => error.position().unwrap_or(Position::START),
        }
    }
}
impl From<ParseError> for ConstructError {
    fn from(error: ParseError) -> Self {
        Self::Parse(error)
    }
}
impl From<WellFormednessError> for ConstructError {
    fn from(error: WellFormednessError) -> Self {
        Self::WellFormed(error)
    }
}
impl From<ExecutionError> for ConstructError {
    fn from(error: ExecutionError) -> Self {
        Self::Execution(error)
    }
}
impl From<SyntaxError> for ConstructError {
    fn from(error: SyntaxError) -> Self {
        Self::Parse(error.into())
    }
}
impl fmt::Display for ConstructError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => error.fmt(f),
            Self::Unsupported { position, part } => {
                write!(f, "{position}: {part} is not supported yet")
            }
            Self::CanBeUnbound { position, variable } => write!(
                f,
                "{position}: {variable} can stay without a value here, and the query goes on \
                 without it; add FILTER (BOUND({variable})) in the same group"
            ),
            Self::Prebound { position, variable } => write!(
                f,
                "{position}: the query cannot give {variable} a value, since it has one already"
            ),
            Self::OrderMatters { position, reason } => {
                write!(
                    f,
                    "{position}: {reason} is not supported yet in rules of SHACL"
                )
            }
            Self::WellFormed(error) => error.fmt(f),
            Self::Execution(error) => error.fmt(f),
            Self::GroupKeys { position } => write!(
                f,
                "{position}: this SELECT has to have the same variables in GROUP BY as before its \
                 aggregates"
            ),
        }
    }
}
impl Error for ConstructError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Parse(error) => Some(error),
            Self::WellFormed(error) => Some(error),
            Self::Execution(error) => Some(error),
            _ => None,
        }
    }
}

macro_rules! unsupported {
    ($($name:ident $text:literal;)+) => {
        /// Parts of SPARQL that a rule cannot have yet.
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
        #[non_exhaustive]
        pub enum UnsupportedSparql {
            $(#[doc = $text] $name,)+
        }
        impl fmt::Display for UnsupportedSparql {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self { $(Self::$name => $text),+ })
            }
        }
    };
}
unsupported! {
    Dataset "FROM";
    Optional "OPTIONAL";
    Union "UNION";
    Minus "MINUS";
    Values "VALUES";
    Service "SERVICE";
    Lateral "LATERAL";
    Exists "EXISTS, but for FILTER NOT EXISTS,";
    ExistsPart "anything but triple patterns and FILTER inside NOT EXISTS";
    Graph "GRAPH, but for GRAPH <urn:graph:base> around a whole pattern,";
    Path "a property path with *, +, ?, | or !";
    Group "a group that is not the first part of the group around it";
    Modifier "HAVING, ORDER BY, LIMIT or OFFSET";
    Select "a SELECT without aggregates, DISTINCT or GROUP BY";
    Aggregate "an aggregate other than COUNT, MIN, MAX and SUM of a variable";
    Temporary "sh:tempTriple";
    SelectPart "anything but triple patterns, FILTER and BIND inside a SELECT";
}
