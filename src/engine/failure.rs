//! How the evaluation of a graph fails.
use super::{id::Id, limit::Limit};
use crate::{entailment::Rdfs12ClosureError, reasoning::ReasoningError, shacl::ShapeError};
use std::{error::Error, fmt, io};

/// Why the evaluation of a graph has no result.
#[derive(Debug)]
pub(crate) enum EvaluationError {
    Rules(ReasoningError<io::Error>),
    Closure(Rdfs12ClosureError<Id, io::Error>),
    /// A strict run found a contradiction, or a graph has no model.
    Inconsistent {
        /// The graph, in words.
        graph: String,
        /// Whether the contradiction was described.
        is_described: bool,
    },
    /// A node expression of a rule or shape has failed for a focus node.
    Expression {
        error: ShapeError,
        /// The node, in words. `None` for a rule without one.
        focus: Option<String>,
        /// The graph, in words.
        graph: String,
    },
    Storage(io::Error),
}
impl EvaluationError {
    /// The limit that ended the evaluation, if one did.
    pub fn limit(&self) -> Option<Limit> {
        match self {
            Self::Rules(error) => Limit::of_rules(error),
            Self::Closure(error) => Limit::of_closure(error),
            Self::Storage(error) => Limit::of_storage(error),
            Self::Inconsistent { .. } | Self::Expression { .. } => None,
        }
    }
}
impl From<ReasoningError<io::Error>> for EvaluationError {
    fn from(error: ReasoningError<io::Error>) -> Self {
        Self::Rules(error)
    }
}
impl From<Rdfs12ClosureError<Id, io::Error>> for EvaluationError {
    fn from(error: Rdfs12ClosureError<Id, io::Error>) -> Self {
        Self::Closure(error)
    }
}
impl From<io::Error> for EvaluationError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}
impl fmt::Display for EvaluationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rules(error) => error.fmt(f),
            Self::Closure(error) => error.fmt(f),
            Self::Storage(error) => error.fmt(f),
            Self::Expression {
                error,
                focus,
                graph,
            } => {
                error.fmt(f)?;
                if let Some(focus) = focus {
                    write!(f, ", for {focus}")?;
                }
                write!(f, " in {graph}")
            }
            Self::Inconsistent {
                graph,
                is_described: true,
            } => write!(f, "{graph} is inconsistent"),
            Self::Inconsistent { graph, .. } => {
                write!(f, "{graph} is inconsistent under the recognized datatypes")
            }
        }
    }
}
impl Error for EvaluationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Rules(error) => error.source(),
            Self::Storage(error) => error.source(),
            // Its text has that of its cause.
            Self::Closure(_) | Self::Inconsistent { .. } | Self::Expression { .. } => None,
        }
    }
}
