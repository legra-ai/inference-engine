//! Shapes that have no result for a node.
use super::pass::Pass;
use crate::{
    engine::{id::Id, store::texts::TextReader},
    shacl::{EvaluationFailure, PartName, ShapeError, Shapes},
};
use std::{collections::HashSet, error::Error, fmt, io};

/// What fails for a node.
#[derive(Clone, Debug)]
pub(super) enum Cause {
    /// The query of the constraint at this place says so.
    Constraint(usize),
    /// The data or an expression asks for the shape, and it has a term that is not supported yet.
    Unsupported,
    /// The shape refers to one that is missing.
    Incomplete,
    /// An expression that has to give shapes gives this term.
    GivesNoShape(u64),
    /// A node expression has no result.
    Expression {
        /// The property of the shape that has it.
        property: &'static str,
        /// The property that says which part of it fails.
        part: PartName,
        failure: EvaluationFailure,
    },
}
/// The places of the shapes that cannot be used.
// bounded: by the statements of the shapes graph.
#[derive(Debug)]
pub(super) struct Unusable {
    /// Only the data and expressions can ask for these.
    pub unsupported: HashSet<usize>,
    /// No node can be checked with these.
    pub incomplete: HashSet<usize>,
}
impl Unusable {
    pub fn of(shapes: &Shapes) -> Self {
        Self {
            unsupported: shapes.unsupported_places().collect(),
            incomplete: shapes.incomplete_places().collect(),
        }
    }
}
/// A shape has no result for a node, neither a good nor a bad one.
#[derive(Debug)]
pub(super) struct QueryFailure {
    shape: usize,
    cause: Cause,
    /// In N-Triples syntax, as is the other one.
    focus: String,
    /// The term that the cause is about.
    given: Option<String>,
}
impl QueryFailure {
    pub fn error(self, shapes: &Shapes) -> ShapeError {
        match self.cause {
            Cause::Constraint(place) => ShapeError::of_query(shapes, self.shape, place, self.focus),
            Cause::Unsupported => shapes.unsupported_at(self.shape),
            Cause::Incomplete => shapes.incomplete_at(self.shape, self.focus),
            Cause::GivesNoShape(_) => {
                let given = self.given.unwrap_or_default();
                ShapeError::of_given(shapes.at(self.shape), given, self.focus)
            }
            Cause::Expression {
                property,
                part,
                failure,
            } => {
                let shape = shapes.at(self.shape);
                ShapeError::of_expression(shape, property, &part, failure, self.focus)
            }
        }
    }
}
impl fmt::Display for QueryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a query of a shape fails for {}", self.focus)
    }
}
impl Error for QueryFailure {}

impl Pass {
    /// The error for a focus node, with the spelling that results have.
    pub async fn failure(&self, shape: usize, cause: Cause, mut focus: u64) -> io::Error {
        let mut reader = TextReader::new(&self.texts);
        let text = async {
            if let Some(spellings) = &self.output.spellings {
                spellings.replace(std::iter::once(&mut focus)).await?;
            }
            let given = match cause {
                Cause::GivesNoShape(given) => {
                    Some(reader.get(Id::from_number(given)).await?.to_owned())
                }
                _ => None,
            };
            let focus = reader.get(Id::from_number(focus)).await?.to_owned();
            Ok((focus, given))
        };
        match text.await {
            Ok((focus, given)) => io::Error::other(QueryFailure {
                shape,
                cause,
                focus,
                given,
            }),
            Err(error) => error,
        }
    }
}
