use datalog_structural_model::{GroundAtom, Program, RuleIndex};
use serde::Serialize;

/// A rule set as Datalog.
///
/// Relations and terms have these forms:
///
/// - a triple is a fact of `rdf_reasoning::TRIPLE_RELATION` with subject, predicate and
///   object; a triple of the base graph is also a fact of
///   [`BASE_TRIPLE_RELATION`](super::BASE_TRIPLE_RELATION), which only `GROUND` reads;
/// - an IRI is a constant as it is, a literal and a blank node of a data block as in
///   canonical N-Triples; a triple term is a term with the relation of a triple.
///
/// To run it, add the facts, and then run the layers in order: in each one the program of
/// the rules that run once, for a single pass, and the other program until it finds
/// nothing new. A binding without a value drops the solution, as `SET` requires.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LoweredRuleSet {
    // bounded: written out in the data blocks of one rule set.
    pub(super) facts: Vec<GroundAtom>,
    // bounded: at most one per rule.
    pub(super) layers: Vec<LoweredLayer>,
    // bounded: rules of one rule set.
    pub(super) without_conclusion: Vec<RuleIndex>,
}
impl LoweredRuleSet {
    /// The triples of the data blocks.
    #[must_use]
    pub fn facts(&self) -> &[GroundAtom] {
        &self.facts
    }
    /// The layers in the order in which they run, as in the checked rule set.
    #[must_use]
    pub fn layers(&self) -> &[LoweredLayer] {
        &self.layers
    }
    /// Rules with an empty head. They have no translation, since they conclude nothing.
    #[must_use]
    pub fn without_conclusion(&self) -> &[RuleIndex] {
        &self.without_conclusion
    }
}

/// The programs of one layer.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct LoweredLayer {
    /// The rules that run once, before the others.
    pub once: LoweredRules,
    /// The rules that run until they find nothing new.
    pub repeated: LoweredRules,
}

/// A Datalog program and where its rules come from.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct LoweredRules {
    pub(super) program: Program,
    // bounded: one per rule of the program.
    pub(super) origins: Vec<RuleIndex>,
}
impl LoweredRules {
    /// The checked program.
    #[must_use]
    pub const fn program(&self) -> &Program {
        &self.program
    }
    /// The rule of the rule set that a rule of the program comes from.
    #[must_use]
    pub fn origin(&self, rule: RuleIndex) -> Option<RuleIndex> {
        self.origins.get(rule.get()).copied()
    }
}
