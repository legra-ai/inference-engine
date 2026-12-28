//! What a store needs to keep one representative for each class of equal terms.
#[cfg(feature = "engine")]
use super::lists::ListNames;
use super::{
    Evidence, Inference, PairNames, ReasoningError, ReasoningStore, TripleSource, bulk::Review,
};
use rdf_reasoning::OwlDatatypeRuleId;
use serde::{Deserialize, Serialize};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";

/// The terms of keys and of cardinality restrictions, which allow at most one member with
/// some values, or one value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SingleName {
    HasKey,
    First,
    Rest,
    Nil,
    MaxCardinality,
    MaxQualifiedCardinality,
    OnProperty,
    OnClass,
    Thing,
}
impl SingleName {
    const ALL: [Self; 9] = [
        Self::HasKey,
        Self::First,
        Self::Rest,
        Self::Nil,
        Self::MaxCardinality,
        Self::MaxQualifiedCardinality,
        Self::OnProperty,
        Self::OnClass,
        Self::Thing,
    ];
    const fn iri(self) -> [&'static str; 2] {
        match self {
            Self::HasKey => [OWL, "hasKey"],
            Self::First => [RDF, "first"],
            Self::Rest => [RDF, "rest"],
            Self::Nil => [RDF, "nil"],
            Self::MaxCardinality => [OWL, "maxCardinality"],
            Self::MaxQualifiedCardinality => [OWL, "maxQualifiedCardinality"],
            Self::OnProperty => [OWL, "onProperty"],
            Self::OnClass => [OWL, "onClass"],
            Self::Thing => [OWL, "Thing"],
        }
    }
}
/// A term for each [`SingleName`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SingleNames<T>(pub [T; SingleName::ALL.len()]);
impl<T> std::ops::Index<SingleName> for SingleNames<T> {
    type Output = T;
    fn index(&self, name: SingleName) -> &T {
        &self.0[name as usize]
    }
}
impl<T: Clone> SingleNames<T> {
    async fn resolve<S>(store: &mut S) -> Result<Self, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        // bounded: the names of `SingleName`.
        let mut terms = Vec::with_capacity(SingleName::ALL.len());
        for name in SingleName::ALL {
            let term = store.resolve_iri(&name.iri().concat()).await;
            terms.push(term.map_err(ReasoningError::Storage)?);
        }
        Ok(Self(std::array::from_fn(|place| terms[place].clone())))
    }
}

/// The terms that the equality rules of OWL 2 RL name, as the representatives that
/// they have at the moment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct EqualityVocabulary<T> {
    pub rdf_type: T,
    pub same_as: T,
    pub different_from: T,
    pub functional: T,
    pub inverse_functional: T,
    pub single: SingleNames<T>,
    /// The names of lists of different terms, if the run respects these.
    pub pairs: Option<PairNames<T>>,
}
impl<T: Clone> EqualityVocabulary<T> {
    /// `apart` is whether the members of an `owl:AllDifferent` stay apart.
    pub async fn resolve<S>(store: &mut S, apart: bool) -> Result<Self, ReasoningError<S::Error>>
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
            single: SingleNames::resolve(store).await?,
            pairs: match apart {
                true => Some(PairNames::resolve(store).await?),
                false => None,
            },
        })
    }
    /// The next fact that two literals are equal because they have the same value.
    pub async fn next_equal_values<S>(
        &self,
        store: &mut S,
    ) -> Result<Option<Inference<T>>, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        let literals = store.next_equal_values().await;
        let literals = literals.map_err(ReasoningError::Storage)?;
        Ok(literals.map(|[first, second]| Inference {
            triple: [first.clone(), self.same_as.clone(), second.clone()],
            evidence: Evidence::EqualValues {
                rule: OwlDatatypeRuleId::DtEq,
                literals: [first, second],
            },
        }))
    }
    /// What the triples of the list of a key are called.
    #[cfg(feature = "engine")]
    pub fn of_lists(&self) -> ListNames<T> {
        let term = |name| self.single[name].clone();
        ListNames {
            first: term(SingleName::First),
            rest: term(SingleName::Rest),
            nil: term(SingleName::Nil),
            same_as: self.same_as.clone(),
        }
    }
}

/// Facts whose equalities a store is to work out.
pub struct EqualityRound<'a, P: TripleSource> {
    pub(crate) vocabulary: EqualityVocabulary<P::Term>,
    /// A view of which every equality was worked out before.
    pub(crate) earlier: Option<&'a P>,
    /// Which of the rows that change the caller decides about.
    #[cfg_attr(
        not(feature = "engine"),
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
    /// The fact that makes them equal. For the values of a functional property or of a
    /// restriction to one value, or the subjects of an inverse functional property, it is
    /// the fact with the second term. For members with the same key it is the fact that
    /// their class has the key. For a term that differs from itself it is the fact that says so.
    pub statement: [T; 3],
    /// Why they cannot be equal.
    pub reason: EqualityConflictReason<T>,
}
/// Why two terms cannot be equal. The terms that are named here are equal to the
/// first and the second term of the conflict.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub enum EqualityConflictReason<T> {
    /// They are stated to be different (`eq-diff1`), or are members of one
    /// `owl:AllDifferent` (`eq-diff2`, `eq-diff3`).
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
