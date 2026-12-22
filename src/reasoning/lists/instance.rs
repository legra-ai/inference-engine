//! Ordinary rules made from a clause and one list.
use crate::reasoning::{
    ReasoningError, ReasoningStore, RuleProgram,
    program::{Atom, Rule, Slot},
};
use rdf_reasoning::OwlListRuleId;
use std::{
    collections::{HashMap, hash_map::Entry},
    num::NonZeroUsize,
};

/// The fact that something has a list: subject, property and first cell.
pub(super) type Axiom<T> = [T; 3];

/// The rules of the shared catalogue for the lengths that were needed.
#[derive(Default)]
pub(super) struct Instances<T> {
    // bounded: one per clause and length. The members of lists that are in memory at
    // the same time are limited, so the lengths are few.
    rules: HashMap<(OwlListRuleId, usize), Rule<T>>,
}
impl<T: Clone + Eq> Instances<T> {
    pub fn new() -> Self {
        Self {
            rules: HashMap::new(),
        }
    }
    /// A clause for a list with these members. A clause that is about each member by
    /// itself has the same rule for a list of that member only.
    pub async fn of<S>(
        &mut self,
        store: &mut S,
        clause: OwlListRuleId,
        axiom: &Axiom<T>,
        members: &[T],
    ) -> Result<Rule<T>, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        let rule = match self.rules.entry((clause, members.len())) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(place) => {
                let length = NonZeroUsize::new(members.len());
                let length = length.unwrap_or_else(|| unreachable!("rdf:nil has no rules"));
                let program = RuleProgram::list(clause, length).resolve(store).await?;
                let rule = program.into_rules().next();
                place.insert(rule.unwrap_or_else(|| unreachable!("each clause has a rule")))
            }
        };
        Ok(rule.for_list(axiom, members))
    }
}
impl<T: Clone + Eq> Rule<T> {
    /// This rule of a list clause for one list. The catalogue fixes the order of the
    /// premises, and so the numbers of the variables: the axiom, then the first cell,
    /// its member, the next cell and so on.
    fn for_list(&self, axiom: &Axiom<T>, members: &[T]) -> Self {
        let listed = 2 * members.len();
        let slot = |slot: &Slot<T>| match slot {
            Slot::Variable(0) => Slot::Constant(axiom[0].clone()),
            Slot::Variable(1) => Slot::Constant(axiom[2].clone()),
            Slot::Variable(v) if *v <= listed => Slot::Constant(members[*v / 2 - 1].clone()),
            Slot::Variable(v) => Slot::Variable(*v - listed - 1),
            Slot::Constant(term) => Slot::Constant(term.clone()),
        };
        let filled = |atom: &Atom<T>| Atom {
            relation: atom.relation,
            slots: atom.slots.iter().map(slot).collect(),
        };
        // The triples of the list are where they were read.
        let premises = self.premises[1 + listed..].iter();
        Self {
            id: self.id,
            given: vec![axiom.clone()],
            head: filled(&self.head),
            premises: premises.map(filled).collect(),
            creations: Vec::new(),
            variables: self.variables - listed - 1,
        }
    }
}
