//! Finite explicit selection of shared optional literal clauses.
use datalog_structural_model::Rule;
use rdf_reasoning::{RdfNumericLiteralRuleId as N, RdfXmlLiteralRuleId as X};
use serde::{Deserialize, Serialize};

/// One explicitly selected shared optional literal-typing clause.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum SelectedLiteralRule {
    /// A selected XSD numeric datatype.
    Numeric(N),
    /// Selected `rdf:XMLLiteral`.
    XmlLiteral(X),
}
impl SelectedLiteralRule {
    /// The exact selected datatype IRI.
    pub const fn datatype_iri(self) -> &'static str {
        match self {
            Self::Numeric(id) => id.datatype_iri(),
            Self::XmlLiteral(id) => id.datatype_iri(),
        }
    }
    /// The shared GrdfD1 definition over validated metadata.
    pub fn definition(self) -> Rule {
        match self {
            Self::Numeric(id) => id.definition(),
            Self::XmlLiteral(id) => id.definition(),
        }
    }
    /// The shared datatype class declarations.
    pub fn class_definitions(self) -> [Rule; 2] {
        match self {
            Self::Numeric(id) => id.class_definitions(),
            Self::XmlLiteral(id) => id.class_definitions(),
        }
    }
}
impl From<N> for SelectedLiteralRule {
    fn from(id: N) -> Self {
        Self::Numeric(id)
    }
}
impl From<X> for SelectedLiteralRule {
    fn from(id: X) -> Self {
        Self::XmlLiteral(id)
    }
}

/// Explicitly selected shared optional literal clauses; graph IRIs never select one.
///
/// The numeric clauses and `rdf:XMLLiteral` extend the mandatory RDF 1.2 map.
/// Duplicates are idempotent, as a datatype map is a set.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LiteralRuleSelection {
    // bounded: one flag per shared numeric clause, indexed by `N::ALL`.
    numeric: [bool; N::ALL.len()],
    xml_literal: bool,
}
impl LiteralRuleSelection {
    /// Select the given numeric clauses.
    pub fn new(ids: &[N]) -> Self {
        ids.iter()
            .fold(Self::default(), |selection, id| selection.with_numeric(*id))
    }
    /// Also select one shared numeric clause.
    #[must_use]
    pub fn with_numeric(mut self, id: N) -> Self {
        self.numeric[Self::index(id)] = true;
        self
    }
    /// Also select the shared `rdf:XMLLiteral` clause.
    #[must_use]
    pub const fn with_xml_literal(mut self, _: X) -> Self {
        self.xml_literal = true;
        self
    }
    /// Whether this numeric clause is selected.
    pub fn contains(self, id: N) -> bool {
        self.numeric[Self::index(id)]
    }
    /// The selected `rdf:XMLLiteral` clause, if any.
    pub const fn xml_literal(self) -> Option<X> {
        if self.xml_literal {
            Some(X::GrdfD1)
        } else {
            None
        }
    }
    /// Whether this clause is selected.
    pub fn contains_rule(self, rule: SelectedLiteralRule) -> bool {
        match rule {
            SelectedLiteralRule::Numeric(id) => self.contains(id),
            SelectedLiteralRule::XmlLiteral(_) => self.xml_literal,
        }
    }
    /// Selected numeric clauses in canonical shared order.
    pub fn iter(self) -> impl Iterator<Item = N> {
        N::ALL.into_iter().filter(move |id| self.contains(*id))
    }
    /// Every selected clause: numeric in canonical order, then `rdf:XMLLiteral`.
    pub fn rules(self) -> impl Iterator<Item = SelectedLiteralRule> {
        self.iter()
            .map(SelectedLiteralRule::Numeric)
            .chain(self.xml_literal().map(SelectedLiteralRule::XmlLiteral))
    }
    /// The selected numeric clause declaring exactly this datatype IRI.
    pub fn find_iri(self, iri: &str) -> Option<N> {
        N::from_datatype_iri(iri).filter(|id| self.contains(*id))
    }
    /// The selected clause of any family declaring exactly this datatype IRI.
    pub fn find_rule(self, iri: &str) -> Option<SelectedLiteralRule> {
        self.find_iri(iri)
            .map(SelectedLiteralRule::Numeric)
            .or_else(|| {
                X::from_datatype_iri(iri)
                    .filter(|_| self.xml_literal)
                    .map(SelectedLiteralRule::XmlLiteral)
            })
    }
    fn index(id: N) -> usize {
        N::ALL
            .iter()
            .position(|candidate| *candidate == id)
            .expect("every shared numeric clause is in its catalogue")
    }
}
impl From<&[N]> for LiteralRuleSelection {
    fn from(ids: &[N]) -> Self {
        Self::new(ids)
    }
}
impl<const K: usize> From<&[N; K]> for LiteralRuleSelection {
    fn from(ids: &[N; K]) -> Self {
        Self::new(ids)
    }
}
impl From<&Vec<N>> for LiteralRuleSelection {
    fn from(ids: &Vec<N>) -> Self {
        Self::new(ids)
    }
}
