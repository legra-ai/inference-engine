//! Programs from parts that were compiled on their own.
use super::{
    ProgramError, Rule, RuleConstant, RuleProgram, RuleReference, Slot, compiler::Constants,
};
use datalog_structural_model::GroundAtom;

impl RuleProgram {
    /// This program with facts of its own, such as those of the `DATA` blocks of a rule
    /// file. They hold in every graph in which the program runs.
    ///
    /// # Errors
    /// The first fact that is no triple of terms.
    pub fn with_data(mut self, data: &[GroundAtom]) -> Result<Self, ProgramError> {
        let mut constants = Constants::of(self.constants);
        for (index, fact) in data.iter().enumerate() {
            let rule = constants.fact(fact).ok().flatten();
            let rule = rule.ok_or(ProgramError::InvalidFact { fact: index })?;
            self.facts.push(rule);
        }
        self.constants = constants.into_terms();
        Ok(self)
    }
    /// This program, and another one that starts when this one is complete.
    pub(crate) fn then(mut self, later: &Self) -> Self {
        let mut constants = Constants::of(self.constants);
        let moved = later.in_terms_of(&mut constants);
        self.facts.extend(moved.facts);
        self.strata.extend(moved.strata);
        self.constants = constants.into_terms();
        self
    }
    /// The same rules, with the positions that some constants have. The new ones are
    /// added.
    fn in_terms_of(&self, constants: &mut Constants) -> Self {
        // bounded: the constants of one finite program.
        let positions: Vec<_> = self
            .constants
            .iter()
            .map(|term| constants.position(term.clone()))
            .collect();
        let moved =
            |rules: &Vec<Rule<usize>>| rules.iter().map(|rule| rule.with(&positions)).collect();
        Self {
            constants: Vec::new(),
            facts: moved(&self.facts),
            strata: self.strata.iter().map(moved).collect(),
        }
    }
    /// The rules of both programs, for one common fixpoint. `self` keeps its strata, and
    /// the rules of `other` belong to each of them, since a conclusion of any stratum can
    /// be a premise of theirs. They are positive and so in one stratum.
    pub(in crate::reasoning) fn with_rules(&self, other: &Self) -> Self {
        debug_assert!(
            other.strata.len() <= 1,
            "rules that many programs share are positive"
        );
        let mut constants = Constants::of(self.constants.clone());
        let other = other.in_terms_of(&mut constants);
        let facts = [other.facts, self.facts.clone()].concat();
        // bounded: the rules of two finite programs.
        let mut strata = self.strata.clone();
        if let Some(rules) = other.strata.first() {
            if strata.is_empty() {
                strata.push(Vec::new());
            }
            for stratum in &mut strata {
                stratum.splice(0..0, rules.iter().cloned());
            }
        }
        Self {
            constants: constants.into_terms(),
            facts,
            strata,
        }
    }
    /// The terms that the program names and that a fact can get from it, each with the rule
    /// that states the fact.
    pub(crate) fn concluded(&self) -> impl Iterator<Item = (RuleReference, &RuleConstant)> {
        let rules = self.facts.iter().chain(self.strata.iter().flatten());
        let slots = rules.flat_map(|rule| rule.head.slots.iter().map(|slot| (rule.id, slot)));
        slots.filter_map(|(rule, slot)| match slot {
            Slot::Constant(position) => Some((rule, &self.constants[*position])),
            Slot::Variable(_) => None,
        })
    }
    /// The terms that the program names.
    #[must_use]
    pub fn constants(&self) -> &[RuleConstant] {
        &self.constants
    }
    /// Whether the program states facts of its own.
    pub(in crate::reasoning) const fn has_facts(&self) -> bool {
        !self.facts.is_empty()
    }
    /// Whether a rule looks into triple terms.
    #[must_use]
    pub fn reads_triple_terms(&self) -> bool {
        self.strata.iter().flatten().any(Rule::reads_triple_terms)
    }
}
