use super::{
    NumericProofSearch,
    values::{self, LexicalBudget, ValueError, Work},
};
use crate::{
    entailment::matcher::{EqualityResult, MatchingEquality},
    reasoning::LiteralTermAccess,
};
use xsd_datatypes::{XsdNumericDatatype as D, XsdNumericValue};

pub(super) struct Comparison<'a, A> {
    pub access: &'a A,
    pub budget: LexicalBudget,
    pub engine: &'a NumericProofSearch,
}
impl<A: LiteralTermAccess> MatchingEquality<A::Term, ValueError<A::Error>> for Comparison<'_, A> {
    fn identity_probes(&self) -> bool {
        false
    }
    async fn equivalent(
        &mut self,
        left: &A::Term,
        right: &A::Term,
        maximum_steps: u64,
    ) -> Result<EqualityResult, ValueError<A::Error>> {
        let mut work = Work::new(maximum_steps);
        let same = self.compare(left, right, &mut work).await?;
        Ok(EqualityResult {
            same,
            steps: work.used,
        })
    }
}
impl<A: LiteralTermAccess> Comparison<'_, A> {
    async fn compare(
        &mut self,
        left: &A::Term,
        right: &A::Term,
        work: &mut Work,
    ) -> Result<bool, ValueError<A::Error>> {
        // bounded: the existing matcher term-pair bound also caps this ground comparison.
        let mut pending = vec![(left.clone(), right.clone())];
        while let Some((left, right)) = pending.pop() {
            work.step(|| self.access.is_cancelled()).await?;
            if left == right {
                continue;
            }
            work.step(|| self.access.is_cancelled()).await?;
            let l = self
                .access
                .triple_term(&left)
                .await
                .map_err(ValueError::Storage)?;
            self.cancelled()?;
            work.step(|| self.access.is_cancelled()).await?;
            let r = self
                .access
                .triple_term(&right)
                .await
                .map_err(ValueError::Storage)?;
            self.cancelled()?;
            match (l, r) {
                (Some(l), Some(r)) => {
                    if pending.len().saturating_add(3) > self.engine.matching.terms.get() as usize {
                        return Err(ValueError::Terms);
                    }
                    pending.extend(l.into_iter().zip(r).rev());
                }
                (None, None) => {
                    let Some(l) = self.value(&left, work).await? else {
                        return Ok(false);
                    };
                    let Some(r) = self.value(&right, work).await? else {
                        return Ok(false);
                    };
                    if l != r {
                        return Ok(false);
                    }
                }
                _ => return Ok(false),
            }
        }
        self.cancelled()?;
        Ok(true)
    }
    async fn value(
        &mut self,
        key: &A::Term,
        work: &mut Work,
    ) -> Result<Option<XsdNumericValue>, ValueError<A::Error>> {
        work.step(|| self.access.is_cancelled()).await?;
        let reader = self
            .access
            .open_literal(key)
            .await
            .map_err(ValueError::Storage)?;
        self.cancelled()?;
        let Some(mut reader) = reader else {
            return Ok(None);
        };
        let selected = self.engine.selected;
        let value = values::inspect(
            &mut reader,
            move |d| match d {
                D::Integer => selected[0],
                D::Decimal => selected[1],
                _ => false,
            },
            &mut self.budget,
            work,
        )
        .await?;
        self.cancelled()?;
        Ok(value)
    }
    fn cancelled(&self) -> Result<(), ValueError<A::Error>> {
        if self.access.is_cancelled() {
            Err(ValueError::Cancelled)
        } else {
            Ok(())
        }
    }
}
