//! What a store needs to keep one representative for each class of equal terms.
use super::{ReasoningError, ReasoningStore, TripleSource, bulk::Review};
use serde::{Deserialize, Serialize};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";

/// The terms that the equality rules of OWL 2 RL name, as the representatives that
/// they have at the moment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct EqualityVocabulary<T> {
    pub rdf_type: T,
    pub same_as: T,
    pub different_from: T,
    pub functional: T,
    pub inverse_functional: T,
}
impl<T> EqualityVocabulary<T> {
    pub async fn resolve<S>(store: &mut S) -> Result<Self, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        let mut term = async |space: &str, name: &str| {
            let term = store.resolve_iri(&format!("{space}{name}")).await;
            term.map_err(ReasoningError::Storage)
        };
        Ok(Self {
            rdf_type: term(RDF, "type").await?,
            same_as: term(OWL, "sameAs").await?,
            different_from: term(OWL, "differentFrom").await?,
            functional: term(OWL, "FunctionalProperty").await?,
            inverse_functional: term(OWL, "InverseFunctionalProperty").await?,
        })
    }
}

/// Facts whose equalities a store is to work out.
pub struct EqualityRound<'a, P: TripleSource> {
    pub(crate) vocabulary: EqualityVocabulary<P::Term>,
    /// A view of which every equality was worked out before.
    pub(crate) earlier: Option<&'a P>,
    /// Which of the rows that change the caller decides about.
    #[cfg_attr(
        not(feature = "cli"),
        expect(dead_code, reason = "only the command keeps representatives")
    )]
    pub(crate) review: Option<Review<P::Term>>,
}

/// Two terms that a fact makes equal and that cannot be equal. The store does not
/// make them so.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqualityConflict<T> {
    /// The two terms.
    pub terms: [T; 2],
    /// The fact that makes them equal. For the values of a functional property, or
    /// the subjects of an inverse functional one, it is the fact with the second
    /// term. For a term that differs from itself it is the fact that says so.
    pub statement: [T; 3],
    /// Why they cannot be equal.
    pub reason: EqualityConflictReason<T>,
}
/// Why two terms cannot be equal. The terms that are named here are equal to the
/// first and the second term of the conflict.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum EqualityConflictReason<T> {
    /// They are stated to be different (`eq-diff1`).
    DeclaredDifferent([T; 2]),
    /// They are literals with different values.
    DifferentValues([T; 2]),
    /// RDF gives each of them a meaning of its own, or it does so for one and the other
    /// is a literal.
    FixedMeanings([T; 2]),
    /// The terms equal to these contradict each other, and are too many to find out
    /// which. The store makes none of them equal.
    TooManyTerms([T; 2]),
}

/// Decides what happens after two terms could not be made equal.
pub(crate) trait EqualityConflicts<S: ReasoningStore>: Send {
    /// An error ends the attempt. Otherwise the terms stay apart and it goes on.
    fn record(
        &mut self,
        store: &mut S,
        conflict: EqualityConflict<S::Term>,
    ) -> impl Future<Output = Result<(), ReasoningError<S::Error>>> + Send;
}

/// Ends the attempt at the first conflict, and keeps it.
pub(crate) struct FirstConflict<T>(pub Option<EqualityConflict<T>>);
impl<S: ReasoningStore> EqualityConflicts<S> for FirstConflict<S::Term> {
    async fn record(
        &mut self,
        _: &mut S,
        conflict: EqualityConflict<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        self.0 = Some(conflict);
        Err(ReasoningError::Inconsistent)
    }
}
