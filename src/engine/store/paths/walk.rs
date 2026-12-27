use super::{
    super::{Env, run::Run, tiers::Tiers},
    neighbours::Neighbours,
    route::Route,
};
use crate::engine::thread::boxed;
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, pin::Pin, sync::Arc};

/// Two nodes: the one that was reached and the one where it started, or the other way round.
pub(in crate::engine::store) type Pair = [u64; 2];
pub(in crate::engine::store) type Pairs = ColumnRun<Pair, 2, Env>;
pub(in crate::engine::store) type PairSession = ColumnSession<Pair, 2, Env>;
/// Rows that are collected before they are sorted.
const TOGETHER: usize = 4096;

/// Follows paths through the statements of a graph.
#[derive(Clone, Copy)]
pub(in crate::engine::store) struct Walk<'a> {
    pub env: &'a Arc<Env>,
    pub runs: &'a [Arc<Run>],
}
impl<'a> Walk<'a> {
    /// The nodes that a route leads to from others, each with where it started.
    // The calls are nested as deep as the path, which has a limit. So what they wait for is boxed.
    pub fn follow<'f>(
        self,
        route: &'f Route,
        from: Pairs,
    ) -> Pin<Box<dyn Future<Output = io::Result<Pairs>> + Send + 'f>>
    where
        'a: 'f,
    {
        Box::pin(async move {
            match route {
                Route::Step(None) => Ok(boxed(|| self.env.sort_few().finish()).await?),
                Route::Step(Some(step)) => {
                    let next = boxed(|| Neighbours::through(*step, self.env, self.runs)).await?;
                    boxed(|| self.step(next, &from)).await
                }
                Route::Others {
                    properties,
                    inverse,
                } => {
                    let next = || Neighbours::others(properties, *inverse, self.env, self.runs);
                    let next = boxed(next).await?;
                    boxed(|| self.step(next, &from)).await
                }
                Route::Sequence(parts) => {
                    let mut reached = from;
                    for part in parts {
                        reached = self.follow(part, reached).await?;
                    }
                    Ok(reached)
                }
                Route::Alternative(parts) => {
                    let mut all: PairSession = self.env.sort_few();
                    for part in parts {
                        all.push_run(self.follow(part, from.clone()).await?);
                    }
                    Ok(boxed(|| all.finish()).await?)
                }
                Route::Optional(route) => {
                    let mut all: PairSession = self.env.sort_few();
                    all.push_run(from.clone());
                    all.push_run(self.follow(route, from).await?);
                    Ok(boxed(|| all.finish()).await?)
                }
                Route::Repeated { route, once } => boxed(|| self.repeat(route, *once, from)).await,
            }
        })
    }
    async fn repeat(self, route: &Route, once: bool, from: Pairs) -> io::Result<Pairs> {
        let mut latest = if once {
            self.follow(route, from).await?
        } else {
            from
        };
        let mut known = Tiers::default();
        while !latest.is_empty() {
            boxed(|| known.push(self.env, latest.clone())).await?;
            let mut next: PairSession = self.env.sort_few();
            for run in known.runs() {
                next = next.without(run.clone());
            }
            next.push_run(self.follow(route, latest).await?);
            latest = boxed(|| next.finish()).await?;
        }
        match boxed(|| known.single(self.env)).await? {
            Some(all) => Ok(all.clone()),
            None => Ok(boxed(|| self.env.sort_few().finish()).await?),
        }
    }
    async fn step(self, mut joined: Neighbours<'_>, from: &Pairs) -> io::Result<Pairs> {
        let mut reached: PairSession = self.env.sort_few();
        // bounded: one block of rows each, and `TOGETHER`.
        let (mut values, mut waiting) = (Vec::new(), Vec::new());
        let mut last = None;
        let mut rows = from.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let at = rows[0][0];
                // The rows of a node can go on in the next block.
                let is_same = last.replace(at) == Some(at);
                if !joined.find(at, is_same) {
                    continue;
                }
                while joined.next(&mut values).await? {
                    for value in &values {
                        waiting.extend(rows.iter().map(|[_, start]| [*value, *start]));
                        if waiting.len() >= TOGETHER {
                            reached.extend(&waiting).await?;
                            waiting.clear();
                        }
                    }
                }
            }
        }
        reached.extend(&waiting).await?;
        Ok(reached.finish().await?)
    }
}
