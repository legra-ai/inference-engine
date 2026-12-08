//! Exact mapped identity with a depth-bounded iterative term stack.
use super::{
    Failure, IdentityBridge, IdentityModel, IsomorphismError, IsomorphismScratch, context::Context,
};
use crate::graph_analysis::DatasetSnapshot;
impl<
    L: DatasetSnapshot,
    R: DatasetSnapshot,
    B: IdentityBridge<L, R>,
    W: IsomorphismScratch<L::Term, R::Term>,
> Context<'_, L, R, B, W>
{
    pub async fn same_term(
        &mut self,
        left: &L::Term,
        right: &R::Term,
    ) -> Result<bool, Failure<L, R, B, W>> {
        // bounded: at most 1+2*configured-depth handle pairs, independent of graph size.
        let mut stack = vec![(left.clone(), right.clone(), 0u32)];
        let mut equal = true;
        while let Some((left, right, depth)) = stack.pop() {
            if depth > self.depth {
                return Err(IsomorphismError::TermDepth);
            }
            self.step().await?;
            let lb = self
                .left
                .is_blank(&left)
                .await
                .map_err(IsomorphismError::Source)?;
            self.check()?;
            self.step().await?;
            let rb = self
                .right
                .is_blank(&right)
                .await
                .map_err(IsomorphismError::Target)?;
            self.check()?;
            if lb || rb {
                if lb && rb {
                    self.step().await?;
                    let mapped = self
                        .scratch
                        .forward(&left)
                        .await
                        .map_err(IsomorphismError::Scratch)?;
                    self.check()?;
                    let mapped = mapped.ok_or(IsomorphismError::ProviderInvariant)?;
                    equal &= mapped == right;
                } else {
                    equal = false
                }
                continue;
            }
            self.step().await?;
            let lt = self
                .left
                .triple_term(&left)
                .await
                .map_err(IsomorphismError::Source)?;
            self.check()?;
            self.step().await?;
            let rt = self
                .right
                .triple_term(&right)
                .await
                .map_err(IsomorphismError::Target)?;
            self.check()?;
            match (lt, rt) {
                (Some(l), Some(r)) => {
                    if self.model == IdentityModel::Rdf11 {
                        return Err(IsomorphismError::UnsupportedModel);
                    }
                    let next = depth
                        .checked_add(1)
                        .ok_or(IsomorphismError::CounterOverflow)?;
                    if next > self.depth {
                        return Err(IsomorphismError::TermDepth);
                    }
                    for (a, b) in l.into_iter().zip(r).rev() {
                        stack.push((a, b, next));
                    }
                }
                (None, None) => {
                    self.step().await?;
                    let result = self
                        .bridge
                        .same_fixed_atomic(self.model, &left, &right, self.bytes)
                        .await
                        .map_err(IsomorphismError::Identity)?;
                    self.check()?;
                    self.bytes = self
                        .bytes
                        .checked_sub(result.bytes)
                        .ok_or(IsomorphismError::IdentityByteLimit)?;
                    equal &= result.equal;
                }
                _ => equal = false,
            }
        }
        self.check()?;
        Ok(equal)
    }
    pub async fn same_triple(
        &mut self,
        left: &[L::Term; 3],
        right: &[R::Term; 3],
    ) -> Result<bool, Failure<L, R, B, W>> {
        let mut equal = true;
        for (left, right) in left.iter().zip(right) {
            equal &= self.same_term(left, right).await?;
        }
        Ok(equal)
    }
}
