//! The limits of a run, as values.
use super::{failure::EvaluationError, id::Id};
use crate::{
    entailment::{Rdfs12ClosureError, ValueModelError},
    reasoning::{self, LiteralTypingError, OccurrenceError, Rdfs12SourceError, ReasoningError},
};
use std::{error::Error, fmt, io};

/// A limit that ends a run before everything is derived.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub(crate) enum Limit {
    /// The memory is full, and no scratch file can take over.
    Memory,
    /// The bytes of the scratch files.
    Scratch,
    /// The inferred facts of all graphs together.
    Inferred,
    /// The work steps of all graphs together.
    Steps,
    /// The rounds of the rules.
    Rounds,
    /// The bytes of one term.
    TermBytes,
    /// How deep triple terms nest.
    Depth,
}
impl Limit {
    /// The limit that caused an error, if one did.
    pub fn behind(error: &(dyn Error + 'static)) -> Option<Self> {
        let mut next = Some(error);
        while let Some(error) = next {
            if let Some(limit) = Self::of(error) {
                return Some(limit);
            }
            next = error.source();
        }
        None
    }
    /// The limit that this error is itself.
    fn of(error: &(dyn Error + 'static)) -> Option<Self> {
        if let Some(limit) = error.downcast_ref::<Self>() {
            Some(*limit)
        } else if let Some(error) = error.downcast_ref::<EvaluationError>() {
            error.limit()
        } else if let Some(error) = error.downcast_ref::<io::Error>() {
            Self::of_storage(error)
        } else if let Some(error) = error.downcast_ref::<ReasoningError<io::Error>>() {
            Self::of_rules(error)
        } else if let Some(error) = error.downcast_ref::<Rdfs12ClosureError<Id, io::Error>>() {
            Self::of_closure(error)
        } else if let Some(error) = error.downcast_ref::<Rdfs12SourceError<Id, io::Error>>() {
            Self::of_source(error)
        } else {
            let error = error.downcast_ref::<OccurrenceError<io::Error>>();
            error.and_then(Self::of_traversal)
        }
    }
    pub(super) fn of_storage(error: &io::Error) -> Option<Self> {
        if error.kind() == io::ErrorKind::OutOfMemory {
            return Some(Self::Memory);
        }
        // The source of such an error is that of its content, not the content.
        Self::behind(error.get_ref()?)
    }
    pub(super) fn of_rules(error: &ReasoningError<io::Error>) -> Option<Self> {
        match error {
            ReasoningError::Storage(error) => Self::of_storage(error),
            ReasoningError::LimitExceeded(limit) => Some(match limit {
                reasoning::Limit::Rounds => Self::Rounds,
                reasoning::Limit::Inferred => Self::Inferred,
                reasoning::Limit::Matches => Self::Steps,
                reasoning::Limit::ListMembers => Self::Memory,
            }),
            _ => None,
        }
    }
    pub(super) fn of_closure(error: &Rdfs12ClosureError<Id, io::Error>) -> Option<Self> {
        match error {
            Rdfs12ClosureError::Preparation(error) => Self::of_source(error),
            Rdfs12ClosureError::Values(error) => match error {
                ValueModelError::Storage(error) => Self::of_storage(error),
                ValueModelError::Traversal(error) => Self::of_traversal(error),
                ValueModelError::InferredLimit => Some(Self::Inferred),
                error => error.source().and_then(Self::behind),
            },
            _ => None,
        }
    }
    fn of_source(error: &Rdfs12SourceError<Id, io::Error>) -> Option<Self> {
        match error {
            Rdfs12SourceError::Reasoning(error) => Self::of_rules(error),
            Rdfs12SourceError::Traversal(error) => Self::of_traversal(error),
            Rdfs12SourceError::Vocabulary { error, .. } => Self::of_storage(error),
            Rdfs12SourceError::VocabularyLimit => Some(Self::TermBytes),
            Rdfs12SourceError::Rounds => Some(Self::Rounds),
            Rdfs12SourceError::Literals(error) => match error {
                LiteralTypingError::Reasoning(error) => Self::of_rules(error),
                LiteralTypingError::OccurrenceLimit => Some(Self::Steps),
                error => error.source().and_then(Self::behind),
            },
            error => error.source().and_then(Self::behind),
        }
    }
    fn of_traversal(error: &OccurrenceError<io::Error>) -> Option<Self> {
        match error {
            OccurrenceError::Storage(error) => Self::of_storage(error),
            OccurrenceError::Cancelled => None,
            OccurrenceError::DepthLimit => Some(Self::Depth),
            OccurrenceError::OccurrenceLimit | OccurrenceError::StepLimit => Some(Self::Steps),
        }
    }
}
impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Memory => "memory limit exceeded",
            Self::Scratch => "scratch byte limit exceeded",
            Self::Inferred => "aggregate inferred tuple limit exceeded",
            Self::Steps => "aggregate work step limit exceeded",
            Self::Rounds => "round limit exceeded",
            Self::TermBytes => "term byte limit exceeded",
            Self::Depth => "nesting limit of triple terms exceeded",
        })
    }
}
impl Error for Limit {}
impl From<Limit> for io::Error {
    fn from(limit: Limit) -> Self {
        Self::other(limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_found_however_deep_it_is() {
        let storage = || io::Error::from(Limit::Scratch);
        assert_eq!(Limit::behind(&storage()), Some(Limit::Scratch));
        let rules = || ReasoningError::Storage(storage());
        assert_eq!(Limit::behind(&rules()), Some(Limit::Scratch));
        let typing = LiteralTypingError::Reasoning(rules());
        let source = Rdfs12SourceError::<Id, _>::Literals(typing);
        let closure = Rdfs12ClosureError::Preparation(source);
        let failed = EvaluationError::from(closure);
        assert_eq!(Limit::behind(&failed), Some(Limit::Scratch));
        let wrapped = io::Error::other(io::Error::other(storage()));
        assert_eq!(Limit::behind(&wrapped), Some(Limit::Scratch));
        // An error that only has the text of one is none.
        let text = io::Error::other(Limit::Scratch.to_string());
        assert_eq!(Limit::behind(&text), None);
    }
    #[test]
    fn the_limits_of_the_rules_are_limits_of_the_run() {
        use reasoning::Limit as L;
        for (inner, limit) in [
            (L::Rounds, Limit::Rounds),
            (L::Inferred, Limit::Inferred),
            (L::Matches, Limit::Steps),
            (L::ListMembers, Limit::Memory),
        ] {
            let error = EvaluationError::from(ReasoningError::LimitExceeded(inner));
            assert_eq!(error.limit(), Some(limit));
        }
        let error = EvaluationError::from(ReasoningError::<io::Error>::Inconsistent);
        assert_eq!(error.limit(), None);
    }
}
