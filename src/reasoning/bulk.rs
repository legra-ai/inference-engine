//! What a store needs to evaluate one round of rules by itself.
use super::{EqualityConflict, Inference, ReasoningError, TripleSource, program::Rule};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};
use std::sync::Arc;

/// Rules to apply to a view, and what the store must know about their results.
pub struct RuleRound<'a, P: TripleSource> {
    pub(crate) rules: &'a [Rule<P::Term>],
    /// Every tuple known at the start of the round.
    pub(crate) view: &'a P,
    /// A view on which every rule was applied before.
    pub(crate) earlier: Option<&'a P>,
    /// Tuples of the view that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    #[cfg_attr(
        not(feature = "cli"),
        expect(dead_code, reason = "only the command evaluates rounds")
    )]
    pub(crate) hidden: Arc<[[P::Term; 3]]>,
    #[cfg_attr(
        not(feature = "cli"),
        expect(dead_code, reason = "only the command evaluates rounds")
    )]
    pub(crate) review: Option<Review<P::Term>>,
    /// Whether the rules find contradictions. Each of their matches is then handed to
    /// the caller with its premises, and none adds a tuple.
    #[cfg_attr(
        not(feature = "cli"),
        expect(dead_code, reason = "only the command evaluates rounds")
    )]
    pub(crate) reports: bool,
}

/// Which derived tuples the caller decides about, one by one.
#[cfg_attr(
    not(feature = "cli"),
    expect(dead_code, reason = "only the command evaluates rounds")
)]
#[derive(Clone)]
pub(crate) struct Review<T> {
    pub rdf_type: T,
    pub subclass: T,
    /// The mapped datatypes as classes, each with the datatypes of which every
    /// literal in the source is known to belong to the class.
    // bounded: one per mapped datatype.
    pub classes: Arc<[(T, RdfMappedDatatypeSet)]>,
    pub map: RdfMappedDatatypeSet,
}

/// One event of a round in bulk.
pub enum RoundStep<T> {
    /// A tuple that the store did not add, for the caller to stage or refuse, or a
    /// match of a rule that finds contradictions.
    Review(Inference<T>),
    /// Two terms that the store did not make equal, because they cannot be.
    Conflict(EqualityConflict<T>),
    /// Every other new tuple is staged.
    Done {
        /// Examined rows.
        matches: u64,
    },
}

/// Asserted rows that one phase over the terms of a graph cannot do without.
///
/// A dictionary that knows what its terms are can leave out all other rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Roots {
    /// Rows in which a container membership property occurs, at any depth.
    ContainerProperties,
    /// Rows with a triple term.
    TripleTerms,
    /// Rows in which a literal occurs, at any depth, of which it is not certain
    /// that every datatype map gives it a value. See [`LiteralDatatypes`].
    ///
    /// [`LiteralDatatypes`]: crate::entailment::LiteralDatatypes
    UncertainLiterals,
}
impl Roots {
    /// The rows that a source offers for this phase, or else all of them.
    pub(crate) async fn of<S: TripleSource>(
        self,
        source: &S,
    ) -> Result<S::Cursor, ReasoningError<S::Error>> {
        let roots = source.scan_roots(self).await;
        match roots.map_err(ReasoningError::Storage)? {
            Some(roots) => Ok(roots),
            None => source
                .scan([None, None, None])
                .await
                .map_err(ReasoningError::Storage),
        }
    }
}

/// Every literal of a graph to type by the datatypes that contain its value.
pub struct LiteralTyping<'a, P: TripleSource> {
    /// The rows with the literals, also those in triple terms.
    pub source: &'a P,
    /// `rdf:type`.
    pub rdf_type: P::Term,
    /// The datatypes of the map, and the terms that name them.
    // bounded: one per mapped datatype.
    pub classes: Vec<(RdfMappedDatatype, P::Term)>,
    /// Whether a literal without certain datatypes just gets the typings that are
    /// known. Otherwise a store must refuse a graph with such a literal, by `None`.
    pub tolerant: bool,
}
