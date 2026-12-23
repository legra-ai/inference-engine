//! Compares the members of a list for a store that cannot do it in bulk.
use super::{
    OwlPairRule, OwlViolation, OwlViolations, PairLists, PairName, PairNames, PairRound,
    checks::Audit,
};
use crate::reasoning::{
    Premises, ReasoningError, ReasoningStore, RuleReference, TripleCursor, TripleSource,
    lists::Kept,
};
use std::sync::Arc;

type StoreError<S> = ReasoningError<<S as ReasoningStore>::Error>;

/// One list in memory.
struct Compared<'a, T> {
    rule: OwlPairRule,
    axioms: [[T; 3]; 2],
    // bounded: as many as `Kept` takes.
    members: Vec<T>,
    names: &'a PairNames<T>,
}
impl<T: Clone + Eq> Compared<'_, T> {
    /// The facts that a member stands for: those with a property, the types with a class,
    /// or what a term is equal to.
    fn facts(&self, member: &T) -> [Option<T>; 3] {
        let member = Some(member.clone());
        match self.rule {
            OwlPairRule::PrpAdp => [None, member, None],
            OwlPairRule::CaxAdc => [None, Some(self.names[PairName::Type].clone()), member],
            OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3 => {
                [member, Some(self.names[PairName::SameAs].clone()), None]
            }
        }
    }
    /// The facts with which a fact of one member can be in conflict, and where these have
    /// their member. `None` if the fact is a conflict by itself.
    fn others(&self, [s, p, o]: &[T; 3]) -> Option<([Option<T>; 3], usize)> {
        let [s, p, o] = [s, p, o].map(|term| Some(term.clone()));
        match self.rule {
            OwlPairRule::PrpAdp => Some(([s, None, o], 1)),
            OwlPairRule::CaxAdc => Some(([s, p, None], 2)),
            OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3 => None,
        }
    }
}

impl<S: ReasoningStore, V: OwlViolations<S>> Audit<'_, S, V> {
    /// Report what the members of a list have in common, though they must not.
    ///
    /// A term with several members is reported for each of them but the last, together with
    /// the next one of the list.
    pub async fn apply_to_pairs(&mut self, rules: &[OwlPairRule]) -> Result<(), StoreError<S>> {
        if rules.is_empty() {
            return Ok(());
        }
        let names = PairNames::resolve(self.store).await?;
        let round = PairRound {
            view: self.view,
            names: &names,
            rules,
            hidden: Arc::new([]),
        };
        let begun = self.store.begin_pairs(round).await;
        if begun.map_err(ReasoningError::Storage)? {
            return self.drain().await;
        }
        let mut lists = PairLists::new(self.view, &names, rules);
        let mut examined = 0;
        while let Some(list) = lists.next().await? {
            let mut listed = match list.members {
                Ok(listed) => listed,
                Err(reason) => {
                    let [_, statement] = list.axioms;
                    let told = self.store.malformed_list(statement, reason).await;
                    told.map_err(ReasoningError::Storage)?;
                    continue;
                }
            };
            Kept::<S::Term>::check(listed.length())?;
            let mut members = Vec::with_capacity(listed.length());
            while let Some(member) = lists.member(&mut listed).await? {
                members.push(member);
            }
            self.count(lists.examined() - examined)?;
            examined = lists.examined();
            let compared = Compared {
                rule: list.rule,
                axioms: list.axioms,
                members,
                names: &names,
            };
            self.compare(&compared).await?;
        }
        self.count(lists.examined() - examined)
    }
    async fn compare(&mut self, list: &Compared<'_, S::Term>) -> Result<(), StoreError<S>> {
        for (place, member) in list.members.iter().enumerate() {
            let further = &list.members[place + 1..];
            if further.is_empty() {
                break;
            }
            let mut facts = self.rows(list.facts(member)).await?;
            while let Some(fact) = self.next(&mut facts).await? {
                let Some((pattern, slot)) = list.others(&fact) else {
                    if Self::find(further, &fact[2]).await.is_some() {
                        self.contradiction(list, vec![fact]).await?;
                    }
                    continue;
                };
                let mut others = self.rows(pattern).await?;
                let mut least: Option<(usize, [S::Term; 3])> = None;
                while let Some(other) = self.next(&mut others).await? {
                    let known = least.as_ref().map_or(further.len(), |(place, _)| *place);
                    if let Some(place) = Self::find(&further[..known], &other[slot]).await {
                        least = Some((place, other));
                    }
                }
                if let Some((_, other)) = least {
                    self.contradiction(list, vec![fact, other]).await?;
                }
            }
        }
        Ok(())
    }
    /// The first place of a term.
    async fn find(members: &[S::Term], term: &S::Term) -> Option<usize> {
        /// Terms that are compared before others get a turn.
        const PART: usize = 64;
        for (part, some) in members.chunks(PART).enumerate() {
            if let Some(place) = some.iter().position(|member| member == term) {
                return Some(part * PART + place);
            }
            crate::cooperative::checkpoint(part as u64 + 1).await;
        }
        None
    }
    async fn contradiction(
        &mut self,
        list: &Compared<'_, S::Term>,
        facts: Vec<[S::Term; 3]>,
    ) -> Result<(), StoreError<S>> {
        let premises = list.axioms.iter().cloned().chain(facts).collect();
        let rule = RuleReference::List(list.rule.clause());
        let violation = OwlViolation::matched(rule, Premises::new(premises));
        self.violations.found(self.store, violation).await
    }
    async fn rows(
        &mut self,
        pattern: [Option<S::Term>; 3],
    ) -> Result<<S::Snapshot as TripleSource>::Cursor, StoreError<S>> {
        let rows = self.view.scan(pattern).await;
        rows.map_err(ReasoningError::Storage)
    }
    async fn next(
        &mut self,
        rows: &mut <S::Snapshot as TripleSource>::Cursor,
    ) -> Result<Option<[S::Term; 3]>, StoreError<S>> {
        let row = rows.next().await.map_err(ReasoningError::Storage)?;
        self.count(u64::from(row.is_some()))?;
        Ok(row)
    }
}
