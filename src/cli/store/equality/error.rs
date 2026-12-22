//! Equalities that end a run.
use std::fmt;

/// Terms that this engine cannot treat as one.
#[derive(Debug)]
pub(in crate::cli) enum EqualityError {
    /// Two terms with a fixed meaning in RDF, or one and a literal.
    FixedTerms([String; 2]),
    /// The equalities of one class contradict each other, and there are more terms
    /// than can be compared in memory.
    LargeContradiction { term: String, terms: usize },
}
impl fmt::Display for EqualityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FixedTerms([first, second]) => write!(
                f,
                "{first} and {second} follow to be equal; their meaning in RDF is fixed and \
                 different"
            ),
            Self::LargeContradiction { term, terms } => write!(
                f,
                "the terms equal to {term} contradict each other, and are more than the {terms} \
                 that fit in memory to find out which; raise --max-memory"
            ),
        }
    }
}
impl std::error::Error for EqualityError {}
