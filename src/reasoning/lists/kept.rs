//! The lists that rules need as a whole, in little memory.
use super::{Axiom, Instances};
use crate::reasoning::{Limit, ReasoningError, ReasoningStore, program::Rule};
use rdf_reasoning::OwlListRuleId;
use std::ops::Range;

/// Lists, and the clause that each of them is for. A rule takes much more memory than a
/// list, so rules are made for some lists at a time.
pub(in crate::reasoning) struct Kept<T> {
    // bounded: one per member at most.
    lists: Vec<Listed<T>>,
    // bounded: `Kept::MEMBERS`.
    members: Vec<T>,
}
struct Listed<T> {
    clause: OwlListRuleId,
    axiom: Axiom<T>,
    members: Range<usize>,
}
impl<T: Clone + Eq> Kept<T> {
    /// Members of all lists together.
    const MEMBERS: usize = 1 << 20;
    /// Premises of the rules that are made together, but for those of the last one.
    const BATCH: usize = 1 << 16;

    pub const fn new() -> Self {
        Self {
            lists: Vec::new(),
            members: Vec::new(),
        }
    }
    pub fn clear(&mut self) {
        self.lists.clear();
        self.members.clear();
    }
    /// Whether so many members can be kept.
    pub const fn check<E>(members: usize) -> Result<(), ReasoningError<E>> {
        if members > Self::MEMBERS {
            return Err(ReasoningError::LimitExceeded(Limit::ListMembers));
        }
        Ok(())
    }
    /// Keep a list for some clauses.
    pub fn add<E>(
        &mut self,
        clauses: &[OwlListRuleId],
        axiom: &Axiom<T>,
        members: &[T],
    ) -> Result<(), ReasoningError<E>> {
        let start = self.members.len();
        Self::check(start + members.len())?;
        self.members.extend_from_slice(members);
        self.lists.extend(clauses.iter().map(|clause| Listed {
            clause: *clause,
            axiom: axiom.clone(),
            members: start..self.members.len(),
        }));
        Ok(())
    }
    /// The rules for the lists from `next` on, as many as belong in one batch. Moves
    /// `next` to the list after them. Nothing after the last list.
    pub(super) async fn rules<S>(
        &self,
        store: &mut S,
        instances: &mut Instances<T>,
        next: &mut usize,
    ) -> Result<Vec<Rule<T>>, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        // bounded: `Kept::BATCH` premises and one rule.
        let mut rules = Vec::new();
        let mut premises = 0;
        for list in &self.lists[*next..] {
            if premises >= Self::BATCH {
                break;
            }
            let members = &self.members[list.members.clone()];
            rules.push(
                instances
                    .of(store, list.clause, &list.axiom, members)
                    .await?,
            );
            premises += members.len();
            *next += 1;
        }
        Ok(rules)
    }
}
