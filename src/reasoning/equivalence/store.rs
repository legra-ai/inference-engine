//! What a store remembers about equal terms.
use crate::reasoning::ReasoningStore;

/// A store that remembers which term represents another one.
///
/// [`Reasoner::run_with_representatives`] uses it instead of the rules that state each
/// fact for every equal term. The store holds one link for each term that has another
/// one as its representative, beside the facts.
///
/// Two scans of one snapshot with the same pattern must return the rows in the same
/// order. Facts must become visible to [`ReasoningStore::contains`] in the order in
/// which they are staged.
///
/// [`Reasoner::run_with_representatives`]: crate::reasoning::Reasoner::run_with_representatives
pub trait RepresentativeStore: ReasoningStore {
    /// The term that was linked last to this one, if any.
    fn linked(
        &mut self,
        term: &Self::Term,
    ) -> impl Future<Output = Result<Option<Self::Term>, Self::Error>> + Send;
    /// Remember that a term is equal to another one, instead of what was linked before.
    fn link(
        &mut self,
        term: Self::Term,
        to: Self::Term,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Whether the first of two different terms is to represent both. This must be a
    /// strict total order that does not change during a run. Names in the rules and
    /// terms with a value come first whatever this says.
    fn precedes(
        &mut self,
        first: &Self::Term,
        second: &Self::Term,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Whether a term is a literal of a recognized datatype. Such a literal is equal
    /// only to others that have the same value.
    fn has_value(
        &mut self,
        term: &Self::Term,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Whether two different terms with [`Self::has_value`] are known to have the same
    /// value.
    fn same_value(
        &mut self,
        first: &Self::Term,
        second: &Self::Term,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}
