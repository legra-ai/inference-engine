//! Finite explicit selection of shared optional datatypes.
use rdf_reasoning::{RdfSelectedDatatype as D, RdfSelectedDatatypeConflictId, RdfValueSpace};

/// Explicitly selected optional datatypes; graph IRIs never select one.
///
/// The selection extends the mandatory RDF 1.2 map with any of the shared
/// `rdf_reasoning::RdfSelectedDatatype` catalogue: every XSD 1.1 datatype usable in D-entailment, `rdf:XMLLiteral`
/// and `rdf:JSON`. Duplicates are idempotent, as a datatype map is a set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiteralRuleSelection {
    // bounded: one flag per shared selectable datatype, indexed by `D::ALL`.
    selected: [bool; D::ALL.len()],
}
impl Default for LiteralRuleSelection {
    fn default() -> Self {
        Self {
            selected: [false; D::ALL.len()],
        }
    }
}
impl LiteralRuleSelection {
    /// Select the given datatypes.
    pub fn new(ids: &[D]) -> Self {
        ids.iter()
            .fold(Self::default(), |selection, id| selection.with(*id))
    }
    /// Also select one datatype.
    #[must_use]
    pub fn with(mut self, id: D) -> Self {
        self.selected[id.index()] = true;
        self
    }
    /// Whether this datatype is selected.
    pub fn contains(self, id: D) -> bool {
        self.selected[id.index()]
    }
    /// Whether nothing beyond the mandatory map is selected.
    pub fn is_empty(self) -> bool {
        !self.selected.contains(&true)
    }
    /// Selected datatypes in canonical shared order.
    pub fn rules(self) -> impl Iterator<Item = D> {
        D::ALL.into_iter().filter(move |id| self.contains(*id))
    }
    /// The mandatory datatypes plus the selected ones.
    pub fn mapped(self) -> rdf_reasoning::RdfMappedDatatypeSet {
        rdf_reasoning::RdfMappedDatatypeSet::with_defaults(self.rules())
    }
    /// The selected datatype with this exact IRI, if any.
    pub fn find_rule(self, iri: &str) -> Option<D> {
        D::from_iri(iri).filter(|id| self.contains(*id))
    }
    /// Whether a selected datatype shares the string value space of the mandatory
    /// `xsd:string`, so `xsd:string` literals must be compared by value too.
    pub fn shares_string_space(self) -> bool {
        self.rules()
            .any(|id| id.value_space() == RdfValueSpace::String)
    }
    /// Every disjoint pair of selected and mandatory datatypes, canonically ordered.
    pub fn conflicts(self) -> impl Iterator<Item = RdfSelectedDatatypeConflictId> {
        // bounded: at most the 40 catalogued datatypes.
        let mut selected = [D::Json; D::ALL.len()];
        let mut count = 0;
        for id in self.rules() {
            selected[count] = id;
            count += 1;
        }
        // bounded: at most 40 × (3 + 39) canonical pairs, independent of graph size.
        let pairs: Vec<_> = RdfSelectedDatatypeConflictId::selected(&selected[..count]).collect();
        pairs.into_iter()
    }
}
impl From<&[D]> for LiteralRuleSelection {
    fn from(ids: &[D]) -> Self {
        Self::new(ids)
    }
}
impl<const K: usize> From<&[D; K]> for LiteralRuleSelection {
    fn from(ids: &[D; K]) -> Self {
        Self::new(ids)
    }
}
impl From<&Vec<D>> for LiteralRuleSelection {
    fn from(ids: &Vec<D>) -> Self {
        Self::new(ids)
    }
}
