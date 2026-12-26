//! The nodes that conform to the conditions of rules.
//!
//! The passes find what is wrong with each shape alone. A node also fails if one of its values
//! fails for a nested shape. The rows about where values come from are read backwards for that,
//! from the innermost shapes to the outermost, without a list of nodes in memory.
use super::{
    Basis, Hierarchy, Output, Plan,
    output::{ResultSession, TraceRow},
    pass::Pass,
};
use crate::{
    engine::store::{Env, Handle, View, equality::Classes},
    shacl::{Conditions, Shape},
};
use shacl_structural_model::Severity;
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// A shape and a node, or the number of a condition and a node.
type Row = [u64; 2];
type Rows = ColumnRun<Row, 2, Env>;
type Session = ColumnSession<Row, 2, Env>;

/// The conditions of the rules of a run, ready for its graphs.
pub(crate) struct KnownConditions {
    conditions: Conditions,
    plan: Arc<Plan>,
    /// Whether a result of each shape matters.
    // bounded: by the shapes.
    matters: Vec<bool>,
}
impl KnownConditions {
    /// Their terms get into the dictionary, before any graph is handed out.
    pub async fn new(storage: &Handle, conditions: Conditions) -> io::Result<Self> {
        let shapes = &conditions.shapes;
        let mut plan = Plan::new(&storage.0.lexicon, shapes, Basis::Inferred).await?;
        plan.traces = true;
        let matters =
            |shape: &Shape| matches!(shape.severity(), Severity::Violation | Severity::Warning);
        Ok(Self {
            plan: Arc::new(plan),
            matters: shapes.iter().map(matters).collect(),
            conditions,
        })
    }
    /// The nodes in a view for which some conditions hold, each with the number of its
    /// condition. `classes` have the representatives in the view.
    pub(in crate::engine::store) async fn conforming(
        &self,
        storage: &Handle,
        view: &View,
        hierarchy: &Hierarchy,
        classes: Option<&Classes>,
        wanted: &[usize],
    ) -> io::Result<Rows> {
        let env = &storage.0.env;
        let lexicon = &storage.0.lexicon;
        let mut names = Pass::names(lexicon).await?;
        let plan = match classes {
            None => self.plan.clone(),
            Some(classes) => {
                for name in &mut names {
                    *name = classes.representative(*name).await?;
                }
                let shapes = &self.conditions.shapes;
                let mut plan = Plan::represented(lexicon, shapes, classes).await?;
                plan.traces = true;
                Arc::new(plan)
            }
        };
        let roots = self.conditions.roots.iter();
        let roots = roots.filter(|(_, condition)| wanted.contains(condition));
        let results: Arc<Mutex<ResultSession>> = Arc::new(Mutex::new(env.sort_few()));
        let pass = Arc::new(Pass {
            env: env.clone(),
            graph: 0,
            runs: view.runs(),
            only: Some(roots.map(|(shape, _)| shape.place()).collect()),
            output: Output::new(env, &plan, &results),
            plan,
        });
        pass.run(hierarchy, names, lexicon.texts()).await?;
        let traces = Pass::take(&pass.output.traces).await?;
        let failed = self.failed(&pass, &traces).await?;
        self.others(env, &traces, failed).await
    }
    /// The conditions that do not hold, by their shapes.
    async fn failed(&self, pass: &Pass, traces: &ColumnRun<TraceRow, 4, Env>) -> io::Result<Rows> {
        let shapes = &pass.plan.shapes;
        // bounded: as deep as shapes are nested.
        let mut layers: Vec<Session> = Vec::new();
        layers.extend(pass.plan.layers.iter().map(|_| pass.env.sort_few()));
        let mut results = Pass::take(&pass.output.results).await?.cursor();
        while let Some(rows) = results.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let shape = rows[0][0] as usize;
                if self.matters[shape] {
                    // bounded: one block of rows.
                    let nodes = rows.iter().map(|[shape, _, _, focus, ..]| [*shape, *focus]);
                    let nodes: Vec<_> = nodes.collect();
                    layers[shapes[shape].layer].extend(&nodes).await?;
                }
            }
        }
        while let Some(layer) = layers.pop() {
            let failed = layer.finish().await?;
            if layers.is_empty() {
                return Ok(failed);
            }
            let mut traces = traces.cursor();
            let mut failed = failed.cursor();
            while let Some(rows) = failed.next().await? {
                for [shape, value] in rows {
                    let first = [*shape, *value, 0, 0];
                    while let Some(rows) = traces.seek(&first).await? {
                        let same = rows.partition_point(|row| row[..2] <= first[..2]);
                        if same == 0 {
                            break;
                        }
                        for rows in rows[..same].chunk_by(|a, b| a[2] == b[2]) {
                            let above = shapes[rows[0][2] as usize].layer;
                            // bounded: one block of rows.
                            let nodes = rows.iter().map(|[.., shape, focus]| [*shape, *focus]);
                            let nodes: Vec<_> = nodes.collect();
                            layers[above].extend(&nodes).await?;
                        }
                        traces.consume(same);
                    }
                }
            }
        }
        pass.env.sort_few().finish().await.map_err(io::Error::from)
    }
    /// The nodes that were looked at and did not fail.
    async fn others(
        &self,
        env: &Arc<Env>,
        traces: &ColumnRun<TraceRow, 4, Env>,
        failed: Rows,
    ) -> io::Result<Rows> {
        let roots = &self.conditions.roots;
        let first = roots.first().map_or(0, |(shape, _)| shape.place()) as u64;
        let mut left: Session = env.sort_few();
        left = left.without(failed);
        let mut rows = traces.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let nodes = rows.iter().filter(|[_, _, shape, _]| *shape >= first);
            let nodes: Vec<_> = nodes.map(|[_, _, shape, focus]| [*shape, *focus]).collect();
            left.extend(&nodes).await?;
        }
        let mut numbered: Session = env.sort_few();
        let mut rows = left.finish().await?.cursor();
        while let Some(rows) = rows.next().await? {
            let number = |shape: u64| roots[(shape - first) as usize].1 as u64;
            // bounded: one block of rows.
            let nodes = rows.iter().map(|[shape, node]| [number(*shape), *node]);
            numbered.extend(&nodes.collect::<Vec<_>>()).await?;
        }
        Ok(numbered.finish().await?)
    }
}
