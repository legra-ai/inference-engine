//! Two-direction catalog and triple membership under one complete binding.
use super::{Failure, IdentityBridge, IsomorphismError, IsomorphismScratch, context::Context};
use crate::{
    graph_analysis::{DatasetSnapshot, GraphNameCursor, GraphSelection},
    reasoning::{TripleCursor, TripleSource},
};
impl<
    L: DatasetSnapshot,
    R: DatasetSnapshot,
    B: IdentityBridge<L, R>,
    W: IsomorphismScratch<L::Term, R::Term>,
> Context<'_, L, R, B, W>
{
    pub async fn verify(
        &mut self,
        left: Option<&GraphSelection<L::GraphName>>,
        right: Option<&GraphSelection<R::GraphName>>,
    ) -> Result<bool, Failure<L, R, B, W>> {
        match (left, right) {
            (Some(left), Some(right)) => {
                let l = self.left_graph(left).await?;
                let r = self.right_graph(right).await?;
                self.graph_pair(&l, &r).await
            }
            (None, None) => self.dataset_pair().await,
            _ => Err(IsomorphismError::ProviderInvariant),
        }
    }
    async fn dataset_pair(&mut self) -> Result<bool, Failure<L, R, B, W>> {
        let left = self.left_graph(&GraphSelection::Default).await?;
        let right = self.right_graph(&GraphSelection::Default).await?;
        let mut equal = self.graph_pair(&left, &right).await?;
        self.step().await?;
        let mut names = self
            .left
            .named_graphs()
            .await
            .map_err(IsomorphismError::Source)?;
        self.check()?;
        loop {
            self.step().await?;
            let name = names.next().await.map_err(IsomorphismError::Source)?;
            self.check()?;
            let Some(name) = name else { break };
            let graph = self
                .left_graph(&GraphSelection::Named(name.clone()))
                .await?;
            if let Some(right) = self.target_name(&name).await? {
                let right = self.right_graph(&GraphSelection::Named(right)).await?;
                equal &= self.graph_pair(&graph, &right).await?;
            } else {
                equal = false;
                self.scan_left(&graph).await?;
            }
        }
        self.step().await?;
        let mut names = self
            .right
            .named_graphs()
            .await
            .map_err(IsomorphismError::Target)?;
        self.check()?;
        loop {
            self.step().await?;
            let name = names.next().await.map_err(IsomorphismError::Target)?;
            self.check()?;
            let Some(name) = name else { break };
            let graph = self
                .right_graph(&GraphSelection::Named(name.clone()))
                .await?;
            if let Some(left) = self.source_name(&name).await? {
                let left = self.left_graph(&GraphSelection::Named(left)).await?;
                equal &= self.graph_pair(&left, &graph).await?;
            } else {
                equal = false;
                self.scan_right(&graph).await?;
            }
        }
        self.check()?;
        Ok(equal)
    }
    async fn target_name(
        &mut self,
        name: &L::GraphName,
    ) -> Result<Option<R::GraphName>, Failure<L, R, B, W>> {
        self.step().await?;
        let term = self
            .bridge
            .source_name_term(name)
            .await
            .map_err(IsomorphismError::Identity)?;
        self.check()?;
        self.step().await?;
        let mut names = self
            .right
            .named_graphs()
            .await
            .map_err(IsomorphismError::Target)?;
        self.check()?;
        let mut found = None;
        loop {
            self.step().await?;
            let next = names.next().await.map_err(IsomorphismError::Target)?;
            self.check()?;
            let Some(next) = next else { break };
            self.step().await?;
            let other = self
                .bridge
                .target_name_term(&next)
                .await
                .map_err(IsomorphismError::Identity)?;
            self.check()?;
            if self.same_term(&term, &other).await? {
                if found.as_ref().is_some_and(|previous| previous != &next) {
                    return Err(IsomorphismError::ProviderInvariant);
                }
                found = Some(next);
            }
        }
        self.check()?;
        Ok(found)
    }
    async fn source_name(
        &mut self,
        name: &R::GraphName,
    ) -> Result<Option<L::GraphName>, Failure<L, R, B, W>> {
        self.step().await?;
        let term = self
            .bridge
            .target_name_term(name)
            .await
            .map_err(IsomorphismError::Identity)?;
        self.check()?;
        self.step().await?;
        let mut names = self
            .left
            .named_graphs()
            .await
            .map_err(IsomorphismError::Source)?;
        self.check()?;
        let mut found = None;
        loop {
            self.step().await?;
            let next = names.next().await.map_err(IsomorphismError::Source)?;
            self.check()?;
            let Some(next) = next else { break };
            self.step().await?;
            let other = self
                .bridge
                .source_name_term(&next)
                .await
                .map_err(IsomorphismError::Identity)?;
            self.check()?;
            if self.same_term(&other, &term).await? {
                if found.as_ref().is_some_and(|previous| previous != &next) {
                    return Err(IsomorphismError::ProviderInvariant);
                }
                found = Some(next);
            }
        }
        self.check()?;
        Ok(found)
    }
    async fn graph_pair(
        &mut self,
        left: &L::Graph,
        right: &R::Graph,
    ) -> Result<bool, Failure<L, R, B, W>> {
        self.step().await?;
        let mut rows = left
            .scan([None, None, None])
            .await
            .map_err(IsomorphismError::Source)?;
        self.check()?;
        let mut equal = true;
        loop {
            self.step().await?;
            let row = rows.next().await.map_err(IsomorphismError::Source)?;
            self.check()?;
            let Some(row) = row else { break };
            self.step().await?;
            let mut candidates = right
                .scan([None, None, None])
                .await
                .map_err(IsomorphismError::Target)?;
            self.check()?;
            let mut found = false;
            loop {
                self.step().await?;
                let candidate = candidates.next().await.map_err(IsomorphismError::Target)?;
                self.check()?;
                let Some(candidate) = candidate else { break };
                found |= self.same_triple(&row, &candidate).await?;
            }
            equal &= found;
        }
        self.step().await?;
        let mut rows = right
            .scan([None, None, None])
            .await
            .map_err(IsomorphismError::Target)?;
        self.check()?;
        loop {
            self.step().await?;
            let row = rows.next().await.map_err(IsomorphismError::Target)?;
            self.check()?;
            let Some(row) = row else { break };
            self.step().await?;
            let mut candidates = left
                .scan([None, None, None])
                .await
                .map_err(IsomorphismError::Source)?;
            self.check()?;
            let mut found = false;
            loop {
                self.step().await?;
                let candidate = candidates.next().await.map_err(IsomorphismError::Source)?;
                self.check()?;
                let Some(candidate) = candidate else { break };
                found |= self.same_triple(&candidate, &row).await?;
            }
            equal &= found;
        }
        self.check()?;
        Ok(equal)
    }
}
