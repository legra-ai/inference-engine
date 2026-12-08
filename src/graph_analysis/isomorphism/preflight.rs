//! Complete traversal of admitted snapshots and indexed deduplication of appearing blanks.
use super::{
    Failure, IdentityBridge, IdentityModel, IsomorphismError, IsomorphismScratch, context::Context,
};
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
    pub async fn preflight_left(
        &mut self,
        selection: Option<&GraphSelection<L::GraphName>>,
    ) -> Result<(), Failure<L, R, B, W>> {
        if let Some(s) = selection {
            let g = self.left_graph(s).await?;
            return self.scan_left(&g).await;
        }
        let g = self.left_graph(&GraphSelection::Default).await?;
        self.scan_left(&g).await?;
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
            self.step().await?;
            let term = self
                .bridge
                .source_name_term(&name)
                .await
                .map_err(IsomorphismError::Identity)?;
            self.check()?;
            self.index_left(term, 0).await?;
            let g = self.left_graph(&GraphSelection::Named(name)).await?;
            self.scan_left(&g).await?;
        }
        self.check()
    }
    pub async fn preflight_right(
        &mut self,
        selection: Option<&GraphSelection<R::GraphName>>,
    ) -> Result<(), Failure<L, R, B, W>> {
        if let Some(s) = selection {
            let g = self.right_graph(s).await?;
            return self.scan_right(&g).await;
        }
        let g = self.right_graph(&GraphSelection::Default).await?;
        self.scan_right(&g).await?;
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
            self.step().await?;
            let term = self
                .bridge
                .target_name_term(&name)
                .await
                .map_err(IsomorphismError::Identity)?;
            self.check()?;
            self.index_right(term, 0).await?;
            let g = self.right_graph(&GraphSelection::Named(name)).await?;
            self.scan_right(&g).await?;
        }
        self.check()
    }
    pub async fn scan_left(&mut self, graph: &L::Graph) -> Result<(), Failure<L, R, B, W>> {
        self.step().await?;
        let mut rows = graph
            .scan([None, None, None])
            .await
            .map_err(IsomorphismError::Source)?;
        self.check()?;
        loop {
            self.step().await?;
            let row = rows.next().await.map_err(IsomorphismError::Source)?;
            self.check()?;
            let Some(row) = row else { break };
            for term in row {
                self.index_left(term, 0).await?;
            }
        }
        self.check()
    }
    pub async fn scan_right(&mut self, graph: &R::Graph) -> Result<(), Failure<L, R, B, W>> {
        self.step().await?;
        let mut rows = graph
            .scan([None, None, None])
            .await
            .map_err(IsomorphismError::Target)?;
        self.check()?;
        loop {
            self.step().await?;
            let row = rows.next().await.map_err(IsomorphismError::Target)?;
            self.check()?;
            let Some(row) = row else { break };
            for term in row {
                self.index_right(term, 0).await?;
            }
        }
        self.check()
    }
    async fn index_left(&mut self, root: L::Term, depth: u32) -> Result<(), Failure<L, R, B, W>> {
        // bounded: depth-first term stack has at most 1+2*configured-depth handles.
        let mut stack = vec![(root, depth)];
        while let Some((term, d)) = stack.pop() {
            if d > self.depth {
                return Err(IsomorphismError::TermDepth);
            }
            self.step().await?;
            let blank = self
                .left
                .is_blank(&term)
                .await
                .map_err(IsomorphismError::Source)?;
            self.check()?;
            if blank {
                self.step().await?;
                self.scratch
                    .insert_source(&term)
                    .await
                    .map_err(IsomorphismError::Scratch)?;
                self.check()?;
                continue;
            }
            self.step().await?;
            let triple = self
                .left
                .triple_term(&term)
                .await
                .map_err(IsomorphismError::Source)?;
            self.check()?;
            if let Some(parts) = triple {
                if self.model == IdentityModel::Rdf11 {
                    return Err(IsomorphismError::UnsupportedModel);
                }
                let next = d.checked_add(1).ok_or(IsomorphismError::CounterOverflow)?;
                if next > self.depth {
                    return Err(IsomorphismError::TermDepth);
                }
                for part in parts.into_iter().rev() {
                    stack.push((part, next));
                }
            }
        }
        self.check()
    }
    async fn index_right(&mut self, root: R::Term, depth: u32) -> Result<(), Failure<L, R, B, W>> {
        // bounded: depth-first term stack has at most 1+2*configured-depth handles.
        let mut stack = vec![(root, depth)];
        while let Some((term, d)) = stack.pop() {
            if d > self.depth {
                return Err(IsomorphismError::TermDepth);
            }
            self.step().await?;
            let blank = self
                .right
                .is_blank(&term)
                .await
                .map_err(IsomorphismError::Target)?;
            self.check()?;
            if blank {
                self.step().await?;
                self.scratch
                    .insert_target(&term)
                    .await
                    .map_err(IsomorphismError::Scratch)?;
                self.check()?;
                continue;
            }
            self.step().await?;
            let triple = self
                .right
                .triple_term(&term)
                .await
                .map_err(IsomorphismError::Target)?;
            self.check()?;
            if let Some(parts) = triple {
                if self.model == IdentityModel::Rdf11 {
                    return Err(IsomorphismError::UnsupportedModel);
                }
                let next = d.checked_add(1).ok_or(IsomorphismError::CounterOverflow)?;
                if next > self.depth {
                    return Err(IsomorphismError::TermDepth);
                }
                for part in parts.into_iter().rev() {
                    stack.push((part, next));
                }
            }
        }
        self.check()
    }
}
