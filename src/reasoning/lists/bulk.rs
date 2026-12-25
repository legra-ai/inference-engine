//! What a store needs to evaluate many lists together.
use super::Kept;
use crate::reasoning::{Review, TripleSource};
use std::sync::Arc;

/// Lists that give rules with a premise for each member, to apply to a view.
#[cfg_attr(
    not(feature = "engine"),
    expect(dead_code, reason = "only the command evaluates lists in bulk")
)]
pub struct ListRound<'a, P: TripleSource> {
    pub(crate) lists: &'a Kept<P::Term>,
    pub(crate) rdf_type: P::Term,
    /// Every tuple known at the moment.
    pub(crate) view: &'a P,
    /// A view for which everything that follows from these lists was derived before.
    pub(crate) earlier: Option<&'a P>,
    /// Tuples of the view that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub(crate) hidden: Arc<[[P::Term; 3]]>,
    /// Derived tuples that the caller decides about. The store leaves a list that can give
    /// one to the executor.
    pub(crate) review: Option<Review<P::Term>>,
}
