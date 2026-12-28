//! What passes have found out about nodes, for those that ask the same.
//!
//! An expression can give a shape that leads to the next node, and so on. If two constraints do
//! that, each node is reached in twice as many ways as the one before it. So a pass only
//! decides about what is not known yet.
use super::{
    Plan,
    output::{FailingRow, Rows},
    shape_use::ShapeUse,
};
use crate::engine::store::Env;
use sort_governor::{ColumnCursor, ColumnSession};
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// Which nodes shapes were asked about, and which of them do not conform.
pub(super) struct Decision {
    /// The use of a shape and the node.
    pub asked: Rows<3>,
    /// By the layer of the shape. It can have nodes of shapes that nobody asked for.
    // bounded: as deep as shapes are nested.
    pub failing: Vec<Rows<2>>,
}
impl Decision {
    pub fn failing_of(&self, plan: &Plan, shape: ShapeUse) -> ColumnCursor<FailingRow, 2, Env> {
        let number = shape.number();
        self.failing[plan.layer(shape)].range([number, 0]..=[number, u64::MAX])
    }
    /// Both together. Passes at the same time can have decided the same.
    async fn with(&self, other: &Self, env: &Arc<Env>) -> io::Result<Self> {
        // bounded: as deep as shapes are nested.
        let mut failing = Vec::with_capacity(self.failing.len());
        for (one, two) in self.failing.iter().zip(&other.failing) {
            failing.push(Self::merged(env, one, two).await?);
        }
        Ok(Self {
            asked: Self::merged(env, &self.asked, &other.asked).await?,
            failing,
        })
    }
    async fn merged<const N: usize>(
        env: &Arc<Env>,
        one: &Rows<N>,
        two: &Rows<N>,
    ) -> io::Result<Rows<N>> {
        let mut both: ColumnSession<[u64; N], N, Env> = env.sort_few();
        both.push_run(one.clone());
        both.push_run(two.clone());
        Ok(both.finish().await?)
    }
}
/// What is known about the statements of one graph, as they are now. A pass gives only what it has
/// decided completely, so a node that leads back to itself is never known.
#[derive(Default)]
pub(super) struct Known(
    // bounded: each has at least twice the rows of the next one. The rows can be on disk.
    Mutex<Vec<Arc<Decision>>>,
);
impl Known {
    pub async fn all(&self) -> Vec<Arc<Decision>> {
        self.0.lock().await.clone()
    }
    pub async fn add(&self, env: &Arc<Env>, decision: Decision) -> io::Result<()> {
        let mut all = self.0.lock().await;
        let mut decision = Arc::new(decision);
        while let Some(last) = all.last()
            && last.asked.rows() < 2 * decision.asked.rows()
        {
            decision = Arc::new(last.with(&decision, env).await?);
            all.pop();
        }
        all.push(decision);
        Ok(())
    }
}
