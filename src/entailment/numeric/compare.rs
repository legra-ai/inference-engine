use super::values::{self, LexicalBudget, ValueError, Work};
use crate::{
    entailment::{
        EntailmentLimits,
        matcher::{EqualityResult, MatchingEquality, Probes},
    },
    reasoning::{LiteralRuleSelection, LiteralTermAccess},
};

// Exact selected-value equality for the shared matcher; XSD identity, not IEEE `==`.
pub(in crate::entailment) struct Comparison<'a, A> {
    access: &'a A,
    budget: LexicalBudget,
    selected: LiteralRuleSelection,
    matching: EntailmentLimits,
}
impl<'a, A> Comparison<'a, A> {
    pub(in crate::entailment) fn new(
        access: &'a A,
        selected: LiteralRuleSelection,
        budget: LexicalBudget,
        matching: EntailmentLimits,
    ) -> Self {
        Self {
            access,
            budget,
            selected,
            matching,
        }
    }
    pub(in crate::entailment) fn lexical_bytes(&self) -> u64 {
        self.budget.bytes
    }
}
impl<A: LiteralTermAccess> MatchingEquality<A::Term, ValueError<A::Error>> for Comparison<'_, A> {
    fn probes(&self) -> Probes {
        Probes::Scan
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
    /// The selected value of a recognized literal, with the work it used.
    pub(in crate::entailment) async fn value_of(
        &mut self,
        term: &A::Term,
        maximum_steps: u64,
    ) -> Result<(Option<rdf_reasoning::RdfSelectedValue>, u64), ValueError<A::Error>> {
        let mut work = Work::new(maximum_steps);
        let value = self.value(term, &mut work).await?;
        Ok((value, work.used))
    }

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
                    if pending.len().saturating_add(3) > self.matching.terms.get() as usize {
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
    ) -> Result<Option<rdf_reasoning::RdfSelectedValue>, ValueError<A::Error>> {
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
        let value = values::inspect(
            &mut reader,
            self.selected,
            values::Recognition::Comparable,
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
