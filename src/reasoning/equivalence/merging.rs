//! Finds the terms that facts make equal, and states facts about representatives.
use super::{
    RepresentativeError, RepresentativeStore,
    limits::AtMostOne,
    links::{Failure, Links},
};
use crate::reasoning::{
    EqualityConflict, EqualityConflictReason, Limit, ReasoningError, RunLimits, TripleCursor,
    TripleSource,
};
use rdf_reasoning::RuleId;

type Pattern<T> = [Option<T>; 3];

/// One pass over the facts that were added since an earlier view.
pub(super) struct Merging<'a, 'b, S: RepresentativeStore> {
    pub links: &'a mut Links<'b, S>,
    pub view: &'a S::Snapshot,
    pub earlier: Option<&'a S::Snapshot>,
    pub examined: &'a mut u64,
    pub limits: RunLimits,
}
/// A property of which the values, or the subjects with the same value, are equal.
struct Functional<T> {
    declaration: [T; 3],
    rule: RuleId,
    /// Where the terms are that share a value, and where that value is.
    equal: usize,
    shared: usize,
}
impl<S: RepresentativeStore> Merging<'_, '_, S> {
    /// Make terms equal, and answer whether any were not before.
    pub async fn unite(
        &mut self,
        at_most_one: &mut AtMostOne<S::Term>,
    ) -> Result<bool, Failure<S>> {
        let same_as = Some(self.links.vocabulary.same_as.clone());
        let mut merged = false;
        let mut rows = self.added([None, same_as, None]).await?;
        while let Some(row) = self.next(&mut rows).await? {
            merged |= self.links.unite([&row[0], &row[2]], &row).await?;
        }
        let vocabulary = self.links.vocabulary.clone();
        let kinds = [
            (vocabulary.functional, RuleId::PrpFp, 2, 0),
            (vocabulary.inverse_functional, RuleId::PrpIfp, 0, 2),
        ];
        for (class, rule, equal, shared) in kinds {
            let pattern = [None, Some(vocabulary.rdf_type.clone()), Some(class)];
            let mut declarations = self.scan(self.view, pattern).await?;
            while let Some(declaration) = self.next(&mut declarations).await? {
                merged |= self
                    .functional(&Functional {
                        declaration,
                        rule,
                        equal,
                        shared,
                    })
                    .await?;
            }
        }
        Ok(merged | self.at_most_one(at_most_one).await?)
    }
    /// Unite what one property makes equal: each term with the first one that shares
    /// its value, so `n` terms take `n` facts and not `n²`.
    async fn functional(&mut self, property: &Functional<S::Term>) -> Result<bool, Failure<S>> {
        let mut earlier = self.earlier;
        if let Some(view) = earlier
            && !self.has(view, &property.declaration).await?
        {
            // Every value counts now, not only the added ones.
            earlier = None;
        }
        let name = Some(property.declaration[0].clone());
        let pattern = [None, name.clone(), None];
        let mut rows = match earlier {
            Some(_) => self.added(pattern).await?,
            None => self.scan(self.view, pattern).await?,
        };
        let mut merged = false;
        while let Some(row) = self.next(&mut rows).await? {
            let mut pattern = [None, name.clone(), None];
            pattern[property.shared] = Some(row[property.shared].clone());
            // Terms that shared it before are equal already.
            let mut first = None;
            if let Some(earlier) = earlier {
                first = self.first(earlier, pattern.clone()).await?;
            }
            if first.is_none() {
                first = self.first(self.view, pattern).await?;
            }
            let Some(first) = first.filter(|first| *first != row) else {
                continue;
            };
            let (a, b) = (&first[property.equal], &row[property.equal]);
            if self.links.representative(a).await? == self.links.representative(b).await? {
                continue;
            }
            let premises = vec![property.declaration.clone(), first.clone(), row.clone()];
            let equal = self.links.equal(a, b);
            self.links.conclude(property.rule, premises, equal).await?;
            merged |= self.links.unite([a, b], &row).await?;
        }
        Ok(merged)
    }
    /// State each fact about the representatives of its terms: every fact after terms
    /// became equal, and otherwise the added ones.
    pub async fn restate(&mut self, merged: bool) -> Result<(), Failure<S>> {
        let mut rows = if merged {
            self.scan(self.view, [None, None, None]).await?
        } else {
            self.added([None, None, None]).await?
        };
        while let Some(row) = self.next(&mut rows).await? {
            let mut names = row.clone();
            for name in &mut names {
                *name = self.links.representative(name).await?;
            }
            if names[1] == self.links.vocabulary.different_from && names[0] == names[2] {
                return Err(RepresentativeError::Conflict(EqualityConflict {
                    terms: [row[0].clone(), row[2].clone()],
                    reason: EqualityConflictReason::DeclaredDifferent([
                        row[0].clone(),
                        row[2].clone(),
                    ]),
                    statement: row,
                }));
            }
            if names != row {
                self.replace(row, names).await?;
            }
        }
        Ok(())
    }
    /// State a fact with other names of its terms, one term after the other.
    async fn replace(&mut self, row: [S::Term; 3], names: [S::Term; 3]) -> Result<(), Failure<S>> {
        let known = self.links.store.contains(&names).await;
        if known.map_err(ReasoningError::Storage)? {
            return Ok(());
        }
        self.links.rename(row, names).await
    }
    async fn has(&mut self, view: &S::Snapshot, row: &[S::Term; 3]) -> Result<bool, Failure<S>> {
        let pattern = row.clone().map(Some);
        Ok(self.first(view, pattern).await?.is_some())
    }
    async fn first(
        &mut self,
        view: &S::Snapshot,
        pattern: Pattern<S::Term>,
    ) -> Result<Option<[S::Term; 3]>, Failure<S>> {
        let mut rows = self.scan(view, pattern).await?;
        self.next(&mut rows).await
    }
    async fn scan(
        &self,
        view: &S::Snapshot,
        pattern: Pattern<S::Term>,
    ) -> Result<<S::Snapshot as TripleSource>::Cursor, Failure<S>> {
        let rows = view.scan(pattern).await;
        Ok(rows.map_err(ReasoningError::Storage)?)
    }
    /// The rows that the earlier view does not have, or all if nobody can tell.
    async fn added(
        &self,
        pattern: Pattern<S::Term>,
    ) -> Result<<S::Snapshot as TripleSource>::Cursor, Failure<S>> {
        if let Some(earlier) = self.earlier {
            let added = self.view.scan_added(earlier, pattern.clone()).await;
            if let Some(rows) = added.map_err(ReasoningError::Storage)? {
                return Ok(rows);
            }
        }
        self.scan(self.view, pattern).await
    }
    async fn next(
        &mut self,
        rows: &mut <S::Snapshot as TripleSource>::Cursor,
    ) -> Result<Option<[S::Term; 3]>, Failure<S>> {
        let row = rows.next().await.map_err(ReasoningError::Storage)?;
        *self.examined += u64::from(row.is_some());
        if *self.examined > self.limits.matches.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Matches).into());
        }
        Ok(row)
    }
}
