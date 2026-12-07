//! Exhaustive iterative permutation search with caller-indexed frames.
use super::{Failure, IdentityBridge, IsomorphismError, IsomorphismScratch, context::Context};
use crate::graph_analysis::{DatasetSnapshot, GraphSelection};
impl<
    L: DatasetSnapshot,
    R: DatasetSnapshot,
    B: IdentityBridge<L, R>,
    W: IsomorphismScratch<L::Term, R::Term>,
> Context<'_, L, R, B, W>
{
    pub async fn search(
        &mut self,
        left: Option<&GraphSelection<L::GraphName>>,
        right: Option<&GraphSelection<R::GraphName>>,
    ) -> Result<bool, Failure<L, R, B, W>> {
        self.step().await?;
        let (n, m) = self
            .scratch
            .counts()
            .await
            .map_err(IsomorphismError::Scratch)?;
        self.check()?;
        if n != m {
            return Ok(false);
        }
        if n == 0 {
            return self.verify(left, right).await;
        }
        let mut depth = 0;
        self.step().await?;
        self.scratch
            .set_next_candidate(0, 0)
            .await
            .map_err(IsomorphismError::Scratch)?;
        self.check()?;
        loop {
            self.step().await?;
            let candidate = self
                .scratch
                .next_candidate(depth)
                .await
                .map_err(IsomorphismError::Scratch)?;
            self.check()?;
            if candidate > n {
                return Err(IsomorphismError::ProviderInvariant);
            }
            if candidate == n {
                if depth == 0 {
                    return Ok(false);
                }
                depth -= 1;
                self.remove_binding(depth).await?;
                continue;
            }
            let next = candidate
                .checked_add(1)
                .ok_or(IsomorphismError::CounterOverflow)?;
            self.step().await?;
            self.scratch
                .set_next_candidate(depth, next)
                .await
                .map_err(IsomorphismError::Scratch)?;
            self.check()?;
            self.step().await?;
            let target = self
                .scratch
                .target_at(candidate)
                .await
                .map_err(IsomorphismError::Scratch)?
                .ok_or(IsomorphismError::ProviderInvariant)?;
            self.check()?;
            self.step().await?;
            let used = self
                .scratch
                .inverse(&target)
                .await
                .map_err(IsomorphismError::Scratch)?;
            self.check()?;
            if used.is_some() {
                continue;
            }
            self.step().await?;
            let source = self
                .scratch
                .source_at(depth)
                .await
                .map_err(IsomorphismError::Scratch)?
                .ok_or(IsomorphismError::ProviderInvariant)?;
            self.check()?;
            self.step().await?;
            self.scratch
                .bind(&source, &target)
                .await
                .map_err(IsomorphismError::Scratch)?;
            self.check()?;
            let next_depth = depth
                .checked_add(1)
                .ok_or(IsomorphismError::CounterOverflow)?;
            if next_depth == n {
                if self.verify(left, right).await? {
                    return Ok(true);
                }
                self.remove_binding(depth).await?;
            } else {
                depth = next_depth;
                self.step().await?;
                self.scratch
                    .set_next_candidate(depth, 0)
                    .await
                    .map_err(IsomorphismError::Scratch)?;
                self.check()?;
            }
        }
    }
    async fn remove_binding(&mut self, depth: u64) -> Result<(), Failure<L, R, B, W>> {
        self.step().await?;
        let source = self
            .scratch
            .source_at(depth)
            .await
            .map_err(IsomorphismError::Scratch)?
            .ok_or(IsomorphismError::ProviderInvariant)?;
        self.check()?;
        self.step().await?;
        let target = self
            .scratch
            .forward(&source)
            .await
            .map_err(IsomorphismError::Scratch)?
            .ok_or(IsomorphismError::ProviderInvariant)?;
        self.check()?;
        self.step().await?;
        self.scratch
            .unbind(&source, &target)
            .await
            .map_err(IsomorphismError::Scratch)?;
        self.check()
    }
}
