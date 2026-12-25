//! The lists that rules need as a whole, in little memory.
use super::{Axiom, Instances};
use crate::reasoning::{Limit, ReasoningError, ReasoningStore, program::Rule};
use rdf_reasoning::OwlListRuleId;
use std::ops::Range;

/// Lists, and the clause that each of them is for. A rule takes much more memory than a
/// list, so rules are made for some lists at a time.
pub(crate) struct Kept<T> {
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
/// One of the lists, and what follows from it.
#[cfg_attr(
    not(feature = "engine"),
    expect(dead_code, reason = "only the command evaluates lists in bulk")
)]
pub(crate) struct KeptList<'a, T> {
    pub clause: OwlListRuleId,
    /// The fact that something has the list: subject, property and first cell.
    pub axiom: &'a [T; 3],
    /// In the order of the list. The same one can be there several times.
    pub members: &'a [T],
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
    pub const fn len(&self) -> usize {
        self.lists.len()
    }
    pub const fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }
    /// All of them, each at the place that [`Self::rules`] knows it by.
    #[cfg_attr(
        not(feature = "engine"),
        expect(dead_code, reason = "only the command evaluates lists in bulk")
    )]
    pub fn lists(&self) -> impl Iterator<Item = KeptList<'_, T>> {
        self.lists.iter().map(|list| KeptList {
            clause: list.clause,
            axiom: &list.axiom,
            members: &self.members[list.members.clone()],
        })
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
    /// The rules for the lists at the next `places`, as many as belong in one batch.
    /// Nothing after the last place.
    pub(super) async fn rules<S>(
        &self,
        store: &mut S,
        instances: &mut Instances<T>,
        places: &mut impl Iterator<Item = usize>,
    ) -> Result<Vec<Rule<T>>, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        // bounded: `Kept::BATCH` premises and one rule.
        let mut rules = Vec::new();
        let mut premises = 0;
        while premises < Self::BATCH
            && let Some(place) = places.next()
        {
            let list = &self.lists[place];
            let members = &self.members[list.members.clone()];
            rules.push(
                instances
                    .of(store, list.clause, &list.axiom, members)
                    .await?,
            );
            premises += members.len();
        }
        Ok(rules)
    }
}
