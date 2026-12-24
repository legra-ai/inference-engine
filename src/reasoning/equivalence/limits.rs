//! Terms that are equal because a restriction or a key allows at most one.
use super::{
    RepresentativeStore,
    links::{Failure, Links},
    merging::Merging,
};
use crate::reasoning::{
    EqualityVocabulary, ReasoningStore, RunReport, Staging,
    counting::Literals,
    join::{Joins, Matches},
    lists::Lists,
    program::{Bindings, Rule},
    round::Round,
    singles::Singles,
};

/// The rules whose matches make two terms equal, but for those that [`Merging`] has
/// itself.
pub(super) struct AtMostOne<T> {
    pub singles: Singles<T>,
    pub keys: Lists<T>,
}
/// Makes the two terms of each match equal.
///
/// A match about terms that are equal already states nothing, so `n` equal terms take a
/// number of facts in proportion to `n`. All pairs of them are looked at.
struct Uniting<'a, T> {
    staging: &'a mut Staging,
    vocabulary: &'a EqualityVocabulary<T>,
    constants: &'a [T],
    merged: bool,
}
impl<S: RepresentativeStore> Matches<S> for Uniting<'_, S::Term> {
    type Error = Failure<S>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Failure<S>> {
        let equal: [S::Term; 3] = rule.head.ground(&bindings);
        let [a, _, b] = &equal;
        if a == b {
            return Ok(());
        }
        let mut links = Links {
            store,
            staging: self.staging,
            vocabulary: self.vocabulary,
            constants: self.constants,
        };
        if links.representative(a).await? == links.representative(b).await? {
            return Ok(());
        }
        let premises = rule.evidence(&bindings);
        links.conclude(rule.id, premises, equal.clone()).await?;
        self.merged |= links.unite([a, b], &equal).await?;
        Ok(())
    }
}
impl<S: RepresentativeStore> Merging<'_, '_, S> {
    /// Make the terms equal of which at most one is allowed, and answer whether any were
    /// not before.
    pub(super) async fn at_most_one(
        &mut self,
        rules: &mut AtMostOne<S::Term>,
    ) -> Result<bool, Failure<S>> {
        let mut merged = false;
        for rule in rules.singles.rules() {
            let wanted = Singles::<S::Term>::NUMBER;
            let mut literals = Literals::open(rule, wanted, self.view).await?;
            loop {
                let store = &mut *self.links.store;
                let rules = literals.rules(store, self.examined, self.limits.matches);
                let rules = rules.await?;
                if rules.is_empty() {
                    break;
                }
                merged |= self.unite_by(&rules, self.earlier).await?;
            }
        }
        let round = Round {
            view: self.view,
            earlier: self.earlier,
            merged: true,
        };
        let mut report = RunReport::default();
        let read = rules
            .keys
            .refresh(
                self.links.store,
                &round,
                self.limits,
                self.links.staging,
                &mut report,
            )
            .await?;
        *self.examined = self.examined.saturating_add(report.matches);
        let earlier = self.earlier.filter(|_| !read);
        let mut next = 0;
        loop {
            let made = rules.keys.next_rules(self.links.store, &mut next).await?;
            if made.is_empty() {
                return Ok(merged);
            }
            merged |= self.unite_by(&made, earlier).await?;
        }
    }
    async fn unite_by(
        &mut self,
        rules: &[Rule<S::Term>],
        earlier: Option<&S::Snapshot>,
    ) -> Result<bool, Failure<S>> {
        let mut uniting = Uniting {
            staging: self.links.staging,
            vocabulary: self.links.vocabulary,
            constants: self.links.constants,
            merged: false,
        };
        let round: Round<'_, <S as ReasoningStore>::Snapshot> = Round {
            view: self.view,
            earlier,
            merged: true,
        };
        for rule in rules {
            let mut joins = Joins {
                store: self.links.store,
                matches: &mut uniting,
                examined: self.examined,
                limit: self.limits.matches,
            };
            round.apply(rule, &mut joins).await?;
        }
        Ok(uniting.merged)
    }
}
