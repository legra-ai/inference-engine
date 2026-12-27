//! A program over the terms of one store.
use super::{Atom, Creation, Negation, Rule, RuleProgram, Slot, Stages};
use crate::reasoning::{ReasoningError, ReasoningStore};

/// The rules of a [`RuleProgram`], with the terms that a store has for its constants.
#[derive(Eq, PartialEq)]
pub(crate) struct ResolvedProgram<T> {
    // bounded: as those of the program.
    pub facts: Vec<Rule<T>>,
    pub stages: Stages<T>,
}
impl<T: Clone> ResolvedProgram<T> {
    /// Every constant, once for each place where a rule has it.
    pub fn constants(&self) -> impl Iterator<Item = T> + '_ {
        let atoms = self.stages.rules().flat_map(|rule| {
            let negated = rule.negations.iter().map(|negation| &negation.atom);
            rule.premises.iter().chain(negated).chain([&rule.head])
        });
        let slots = atoms.flat_map(|atom| &atom.slots);
        let calculations = self.stages.rules().flat_map(|rule| &rule.calculations);
        let operands = calculations.flat_map(|calculation| {
            // bounded: the operands of one expression.
            let mut operands = Vec::new();
            calculation
                .expression()
                .visit(&mut |slot| operands.push(slot));
            operands
        });
        slots.chain(operands).filter_map(|slot| match slot {
            Slot::Constant(term) => Some(term.clone()),
            Slot::Variable(_) => None,
        })
    }
    /// All rules, whatever their stratum.
    pub fn into_rules(self) -> impl Iterator<Item = Rule<T>> {
        self.facts.into_iter().chain(self.stages.into_rules())
    }
}
impl RuleProgram {
    /// Let the store add new subclasses to the relations that have some. Returns whether it did.
    pub(in crate::reasoning) async fn find_subclasses<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<bool, ReasoningError<S::Error>> {
        if !self.relations.have_subclasses() {
            return Ok(false);
        }
        let found = store.find_subclasses(self).await;
        found.map_err(ReasoningError::Storage)
    }
    /// Whether the last round found new pairs of nodes that a path connects, which rules have to
    /// read in the next one.
    pub(in crate::reasoning) fn found_paths<S: ReasoningStore>(&self, store: &mut S) -> bool {
        self.relations.have_paths() && store.found_paths()
    }
    /// Let the store find the nodes that conform to the conditions of the rules, and what their
    /// queries make.
    pub(in crate::reasoning) async fn evaluate_queries<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<(), ReasoningError<S::Error>> {
        if !self.relations.have_evaluated() {
            return Ok(());
        }
        let found = store.evaluate_queries(self).await;
        found.map_err(ReasoningError::Storage)
    }
    /// Look up each constant once.
    pub(crate) async fn resolve<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<ResolvedProgram<S::Term>, ReasoningError<S::Error>> {
        let mut terms = Vec::with_capacity(self.constants.len());
        for constant in &self.constants {
            let term = store.resolve_constant(constant).await;
            let term = term.map_err(ReasoningError::Storage)?;
            terms.push(term.ok_or(ReasoningError::UnsupportedConstant)?);
        }
        let resolved = |rules: &Vec<Rule<usize>>| rules.iter().map(|r| r.with(&terms)).collect();
        Ok(ResolvedProgram {
            facts: resolved(&self.facts),
            stages: Stages::new(self.strata.iter().map(resolved), self.goes_on),
        })
    }
}
impl Rule<usize> {
    pub(super) fn with<T: Clone>(&self, terms: &[T]) -> Rule<T> {
        Rule {
            id: self.id,
            // Only a rule over the terms of a store has any.
            given: Vec::new(),
            head: self.head.with(terms),
            premises: self.premises.iter().map(|atom| atom.with(terms)).collect(),
            calculations: self
                .calculations
                .iter()
                .map(|calculation| calculation.map(&mut |slot| slot.with(terms)))
                .collect(),
            negations: self
                .negations
                .iter()
                .map(|negation| Negation {
                    atom: negation.atom.with(terms),
                    watched: negation.watched,
                })
                .collect(),
            creations: self
                .creations
                .iter()
                .map(|creation| Creation {
                    variable: creation.variable,
                    triple: creation.triple.with(terms),
                })
                .collect(),
            grouping: self.grouping.clone(),
            only_rdf: self.only_rdf,
            restates: self.restates,
            variables: self.variables,
        }
    }
}
impl Slot<usize> {
    fn with<T: Clone>(&self, terms: &[T]) -> Slot<T> {
        match self {
            Self::Constant(constant) => Slot::Constant(terms[*constant].clone()),
            Self::Variable(variable) => Slot::Variable(*variable),
        }
    }
}
impl Atom<usize> {
    fn with<T: Clone>(&self, terms: &[T]) -> Atom<T> {
        let slots = self.slots.iter().map(|slot| slot.with(terms));
        Atom {
            relation: self.relation,
            slots: slots.collect(),
        }
    }
}
