//! What a store needs to evaluate one round of rules by itself.
use super::{Inference, TripleSource, plan::Clause};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::sync::Arc;

/// Rules to apply to a view, and what the store must know about their results.
pub struct RuleRound<'a, P: TripleSource> {
    pub(crate) clauses: &'a [Clause<P::Term>],
    /// Every tuple known at the start of the round.
    pub(crate) view: &'a P,
    /// A view on which every rule was applied before.
    pub(crate) earlier: Option<&'a P>,
    /// Tuples of the view that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub(crate) hidden: Arc<[[P::Term; 3]]>,
    pub(crate) review: Option<Review<P::Term>>,
}

/// Which derived tuples the caller decides about, one by one.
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
    /// A tuple that the store did not add, for the caller to stage or refuse.
    Review(Inference<T>),
    /// Every other new tuple is staged.
    Done {
        /// Examined rows.
        matches: u64,
    },
}
