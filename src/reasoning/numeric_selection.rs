//! Finite explicit selection of shared numeric literal clauses.
use rdf_reasoning::RdfNumericLiteralRuleId as N;

/// Explicitly selected shared numeric clauses; graph IRIs never select one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct NumericRuleSelection {
    // bounded: one flag per shared clause, indexed by `N::ALL`.
    selected: [bool; N::ALL.len()],
}
impl NumericRuleSelection {
    /// Select the given clauses; duplicates are idempotent.
    pub fn new(ids: &[N]) -> Self {
        let mut selection = Self::default();
        for id in ids {
            selection.selected[Self::index(*id)] = true;
        }
        selection
    }
    /// Whether this clause is selected.
    pub fn contains(self, id: N) -> bool {
        self.selected[Self::index(id)]
    }
    /// Selected clauses in canonical shared order.
    pub fn iter(self) -> impl Iterator<Item = N> {
        N::ALL.into_iter().filter(move |id| self.contains(*id))
    }
    /// The selected clause declaring exactly this datatype IRI.
    pub fn find_iri(self, iri: &str) -> Option<N> {
        N::from_datatype_iri(iri).filter(|id| self.contains(*id))
    }
    fn index(id: N) -> usize {
        N::ALL
            .iter()
            .position(|candidate| *candidate == id)
            .expect("every shared numeric clause is in its catalogue")
    }
}
