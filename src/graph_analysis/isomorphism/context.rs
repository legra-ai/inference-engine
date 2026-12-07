//! Bounded shared operation state, never graph-sized relations.
use super::{Failure, IdentityBridge, IdentityModel, IsomorphismError, IsomorphismScratch};
use crate::graph_analysis::{DatasetSnapshot, GraphSelection};

pub(super) struct Context<
    'a,
    L: DatasetSnapshot,
    R: DatasetSnapshot,
    B: IdentityBridge<L, R>,
    W: IsomorphismScratch<L::Term, R::Term>,
> {
    pub left: &'a L,
    pub right: &'a R,
    pub bridge: &'a B,
    pub scratch: &'a mut W,
    pub model: IdentityModel,
    pub remaining: u64,
    pub bytes: u64,
    pub depth: u32,
    pub used: u64,
}
impl<
    L: DatasetSnapshot,
    R: DatasetSnapshot,
    B: IdentityBridge<L, R>,
    W: IsomorphismScratch<L::Term, R::Term>,
> Context<'_, L, R, B, W>
{
    pub fn check(&self) -> Result<(), Failure<L, R, B, W>> {
        if self.left.is_cancelled() || self.right.is_cancelled() {
            Err(IsomorphismError::Cancelled)
        } else {
            Ok(())
        }
    }
    pub async fn step(&mut self) -> Result<(), Failure<L, R, B, W>> {
        self.check()?;
        if self.remaining == 0 {
            return Err(IsomorphismError::StepLimit);
        }
        self.remaining -= 1;
        self.used = self
            .used
            .checked_add(1)
            .ok_or(IsomorphismError::CounterOverflow)?;
        crate::cooperative::checkpoint(self.used).await;
        self.check()
    }
    pub async fn left_graph(
        &mut self,
        selection: &GraphSelection<L::GraphName>,
    ) -> Result<L::Graph, Failure<L, R, B, W>> {
        self.step().await?;
        let result = match selection {
            GraphSelection::Default => Some(
                self.left
                    .default_graph()
                    .await
                    .map_err(IsomorphismError::Source)?,
            ),
            GraphSelection::Named(name) => self
                .left
                .named_graph(name)
                .await
                .map_err(IsomorphismError::Source)?,
        };
        self.check()?;
        result.ok_or(IsomorphismError::ProviderInvariant)
    }
    pub async fn right_graph(
        &mut self,
        selection: &GraphSelection<R::GraphName>,
    ) -> Result<R::Graph, Failure<L, R, B, W>> {
        self.step().await?;
        let result = match selection {
            GraphSelection::Default => Some(
                self.right
                    .default_graph()
                    .await
                    .map_err(IsomorphismError::Target)?,
            ),
            GraphSelection::Named(name) => self
                .right
                .named_graph(name)
                .await
                .map_err(IsomorphismError::Target)?,
        };
        self.check()?;
        result.ok_or(IsomorphismError::ProviderInvariant)
    }
}
