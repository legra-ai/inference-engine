//! Complete existential blank-node bijection search over caller storage.
mod context;
mod preflight;
mod provider;
mod search;
mod terms;
mod types;
mod verify;
use crate::{
    entailment::EntailmentTerms,
    graph_analysis::{DatasetSnapshot, GraphSelection},
};
use context::Context;
pub use provider::{IdentityBridge, IdentityComparison, IsomorphismScratch};
pub use types::{IdentityModel, IsomorphismError, IsomorphismLimits};

/// Complete finite bijection finder; factorial work is bounded explicitly.
#[derive(Clone, Copy, Debug)]
pub struct IsomorphismFinder {
    model: IdentityModel,
    limits: IsomorphismLimits,
}
impl IsomorphismFinder {
    /// Select admitted term identity and global work/byte/depth limits.
    pub const fn new(model: IdentityModel, limits: IsomorphismLimits) -> Self {
        Self { model, limits }
    }
    /// The selected identity model, without automatic revision conversion.
    pub const fn identity_model(&self) -> IdentityModel {
        self.model
    }
    /// Find an isomorphism between complete immutable datasets, including empty graphs.
    ///
    /// # Errors
    /// Any incomplete scan/search/identity/scratch operation refuses a Boolean.
    pub async fn dataset_isomorphic<L, R, B, W>(
        &self,
        left: &L,
        right: &R,
        bridge: &B,
        scratch: &mut W,
    ) -> Result<bool, Failure<L, R, B, W>>
    where
        L: DatasetSnapshot,
        R: DatasetSnapshot,
        B: IdentityBridge<L, R>,
        W: IsomorphismScratch<L::Term, R::Term>,
    {
        self.execute(left, right, bridge, scratch, None, None).await
    }
    /// Find an isomorphism of two selected graphs, ignoring their graph labels.
    ///
    /// # Errors
    /// Missing graphs, incomplete reads or exhausted bounds refuse a Boolean.
    pub async fn graph_isomorphic<L, R, B, W>(
        &self,
        left: &L,
        left_graph: &GraphSelection<L::GraphName>,
        right: &R,
        right_graph: &GraphSelection<R::GraphName>,
        bridge: &B,
        scratch: &mut W,
    ) -> Result<bool, Failure<L, R, B, W>>
    where
        L: DatasetSnapshot,
        R: DatasetSnapshot,
        B: IdentityBridge<L, R>,
        W: IsomorphismScratch<L::Term, R::Term>,
    {
        self.execute(
            left,
            right,
            bridge,
            scratch,
            Some(left_graph),
            Some(right_graph),
        )
        .await
    }
    async fn execute<L, R, B, W>(
        &self,
        left: &L,
        right: &R,
        bridge: &B,
        scratch: &mut W,
        left_graph: Option<&GraphSelection<L::GraphName>>,
        right_graph: Option<&GraphSelection<R::GraphName>>,
    ) -> Result<bool, Failure<L, R, B, W>>
    where
        L: DatasetSnapshot,
        R: DatasetSnapshot,
        B: IdentityBridge<L, R>,
        W: IsomorphismScratch<L::Term, R::Term>,
    {
        let mut c = Context {
            left,
            right,
            bridge,
            scratch,
            model: self.model,
            remaining: self.limits.steps,
            bytes: self.limits.bytes,
            depth: self.limits.depth,
            used: 0,
        };
        c.check()?;
        if c.remaining < 2 {
            return Err(IsomorphismError::StepLimit);
        }
        c.remaining -= 1; // Reserve finalization BEFORE acquiring the scratch lease.
        c.step().await?;
        c.scratch.begin().await.map_err(IsomorphismError::Scratch)?;
        let result = async {
            c.check()?;
            c.preflight_left(left_graph).await?;
            c.preflight_right(right_graph).await?;
            c.search(left_graph, right_graph).await
        }
        .await;
        // Reserved operation: do not gate cleanup on cancellation or exhausted work.
        let cleanup = c.scratch.finalize().await;
        if let Err(error) = cleanup {
            return Err(IsomorphismError::Cleanup {
                prior: result.err().map(Box::new),
                error,
            });
        }
        match result {
            Err(error) => Err(error),
            Ok(value) => {
                c.check()?;
                Ok(value)
            }
        }
    }
}
type Failure<L, R, B, W> = IsomorphismError<
    <L as EntailmentTerms>::Error,
    <R as EntailmentTerms>::Error,
    <B as IdentityBridge<L, R>>::Error,
    <W as IsomorphismScratch<<L as EntailmentTerms>::Term, <R as EntailmentTerms>::Term>>::Error,
>;
#[cfg(test)]
mod tests;
