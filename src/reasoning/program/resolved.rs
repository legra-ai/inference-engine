//! A program over the terms of one store.
use super::{Atom, Creation, Rule, RuleProgram, Slot};
use crate::reasoning::{ReasoningError, ReasoningStore};

/// The rules of a [`RuleProgram`], with the terms that a store has for its constants.
#[derive(Eq, PartialEq)]
pub(crate) struct ResolvedProgram<T> {
    // bounded: as those of the program.
    pub facts: Vec<Rule<T>>,
    // bounded: as those of the program.
    pub strata: Vec<Vec<Rule<T>>>,
}
impl<T: Clone> ResolvedProgram<T> {
    /// Every constant, once for each place where a rule has it.
    pub fn constants(&self) -> impl Iterator<Item = T> + '_ {
        let rules = self.strata.iter().flatten();
        let atoms = rules.flat_map(|rule| rule.premises.iter().chain([&rule.head]));
        let slots = atoms.flat_map(|atom| &atom.slots);
        slots.filter_map(|slot| match slot {
            Slot::Constant(term) => Some(term.clone()),
            Slot::Variable(_) => None,
        })
    }
    /// All rules, whatever their stratum.
    pub fn into_rules(self) -> impl Iterator<Item = Rule<T>> {
        let strata = self.strata.into_iter().flatten();
        self.facts.into_iter().chain(strata)
    }
}
impl RuleProgram {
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
            strata: self.strata.iter().map(resolved).collect(),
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
            creations: self
                .creations
                .iter()
                .map(|creation| Creation {
                    variable: creation.variable,
                    triple: creation.triple.with(terms),
                })
                .collect(),
            variables: self.variables,
        }
    }
}
impl Atom<usize> {
    fn with<T: Clone>(&self, terms: &[T]) -> Atom<T> {
        let slots = self.slots.iter().map(|slot| match slot {
            Slot::Constant(constant) => Slot::Constant(terms[*constant].clone()),
            Slot::Variable(variable) => Slot::Variable(*variable),
        });
        Atom {
            relation: self.relation,
            slots: slots.collect(),
        }
    }
}
