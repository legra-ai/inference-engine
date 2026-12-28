//! What a shapes graph wants to be inferred before its shapes are used.
use super::{ShapeError, ShapeProblem, discovery::Kinds, values::Values, vocabulary as v};
use rdf_structural_model::Term;
use std::fmt;

/// An entailment regime that `sh:entailment` can ask for.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum Entailment {
    /// The closure of RDFS.
    Rdfs,
    /// All rules of OWL 2 RL.
    Owl2Rl,
    /// The SHACL rules of the shapes graph, or some rule sets of it.
    Rules,
}
impl Entailment {
    const KNOWN: [(&str, Self); 3] = [
        ("http://www.w3.org/ns/entailment/RDFS", Self::Rdfs),
        ("http://www.w3.org/ns/owl-profile/RL", Self::Owl2Rl),
        (v::RULES_ENTAILMENT, Self::Rules),
    ];

    pub(super) fn of(value: &Term, kinds: &Kinds<'_>) -> Option<Self> {
        if kinds.rule_sets.has(value) {
            return Some(Self::Rules);
        }
        let mut known = Self::KNOWN.into_iter();
        known.find_map(|(iri, entailment)| v::is(value, iri).then_some(entailment))
    }
}
impl fmt::Display for Entailment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Rdfs => "RDFS",
            Self::Owl2Rl => "OWL 2 RL",
            Self::Rules => "its SHACL rules",
        })
    }
}
impl Values<'_> {
    /// Those that this node of the shapes graph asks for.
    pub fn entailments(self, kinds: &Kinds<'_>) -> Result<Vec<Entailment>, ShapeError> {
        let found = self.all(v::ENTAILMENT).map(|value| {
            Entailment::of(value, kinds)
                .ok_or_else(|| self.error(v::ENTAILMENT, ShapeProblem::Unsupported))
        });
        found.collect()
    }
}
