//! Partial matches that can only derive a fact that they are made of.
use super::rule::Step;
use crate::{
    engine::id::Id,
    reasoning::program::{Atom, Rule, Slot},
};

/// When the conclusion of a rule is the same row as one of its premises.
///
/// With `c ≡ c`, the rule `c ≡ d, x a c → x a d` derives `x a c` from `x a c`, for
/// every `x`. A closure has such a row for each class and each property, so without
/// this test the rules read every fact again to derive nothing.
pub(super) struct Restatement {
    /// The conclusion is the premise if and only if both of each pair are equal.
    // bounded: three positions of one atom.
    pairs: Vec<[Slot<Id>; 2]>,
}
impl Restatement {
    fn new(head: &Atom<Id>, premise: &Atom<Id>) -> Self {
        let pairs = head.fields::<3>().iter().zip(premise.fields::<3>());
        Self {
            pairs: pairs
                .filter(|(head, premise)| head != premise)
                .map(|(head, premise)| [*head, *premise])
                .collect(),
        }
    }
    fn is_decided(&self, known: &[bool]) -> bool {
        self.pairs.iter().flatten().all(|slot| slot.is_known(known))
    }
    /// Whether every match with these values derives one of its own premises.
    pub fn holds(&self, bindings: &[Id]) -> bool {
        self.pairs
            .iter()
            .all(|[head, premise]| head.value(bindings) == premise.value(bindings))
    }
    /// Give each step the restatements that are decided once it is read. The last
    /// step does not need them: it compares whole rows.
    pub fn assign(rule: &Rule<Id>, steps: &mut [Step]) {
        let premises = rule.premises.iter();
        let premises = premises.filter(|premise| premise.is_restated_by(&rule.head));
        // bounded: the premises of one finite rule.
        let mut open: Vec<_> = premises
            .map(|premise| Self::new(&rule.head, premise))
            .collect();
        let mut known = vec![false; rule.variables];
        let before = steps.len().saturating_sub(1);
        for step in &mut steps[..before] {
            rule.premises[step.premise].learn(&mut known);
            let decided;
            (decided, open) = open.into_iter().partition(|one| one.is_decided(&known));
            step.restated = decided;
        }
    }
}
