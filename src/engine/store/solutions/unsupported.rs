use crate::sparql_syntax::Position;
use std::fmt;

/// A part of a query that cannot be evaluated yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct UnsupportedQuery {
    /// Where it stands, or the element that has it.
    pub position: Position,
    pub construct: Construct,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Construct {
    /// A keyword, or the name of a part of the grammar.
    Named(&'static str),
    /// A part of an expression, in the words of whoever refuses it.
    Expression(String),
    /// `BIND` in an `EXISTS` for a variable that has a value outside. SPARQL does not say what
    /// that means.
    BoundOutside(String),
    /// More variables than a row has columns.
    TooManyVariables { most: usize },
}
impl fmt::Display for UnsupportedQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.position, self.construct)
    }
}
impl fmt::Display for Construct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => write!(f, "{name} is not supported yet"),
            Self::Expression(reason) => f.write_str(reason),
            Self::BoundOutside(variable) => write!(
                f,
                "{variable} can have a value outside of this EXISTS, so it cannot get one here"
            ),
            Self::TooManyVariables { most } => write!(
                f,
                "more than {most} variables together are not supported, where blank nodes count \
                 too, and those that an EXISTS shares with the query twice"
            ),
        }
    }
}
impl std::error::Error for UnsupportedQuery {}
