//! The nodes that conform to the conditions of rules.
use super::{
    Basis, Hierarchy, Output, Plan,
    output::{ResultSession, Rows},
    pass::Pass,
    plan::ShapeUse,
};
use crate::{
    engine::store::{Env, Handle, View, equality::Classes},
    shacl::Conditions,
};
use sort_governor::ColumnSession;
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// The use of a shape and a node, or the number of a condition and a node.
type Session = ColumnSession<[u64; 2], 2, Env>;

/// The conditions of the rules of a run, ready for its graphs.
pub(crate) struct KnownConditions {
    conditions: Conditions,
    plan: Arc<Plan>,
}
impl KnownConditions {
    /// Their terms get into the dictionary, before any graph is handed out.
    pub async fn new(storage: &Handle, conditions: Conditions) -> io::Result<Self> {
        let shapes = &conditions.shapes;
        let mut plan = Plan::new(&storage.0.lexicon, shapes, Basis::Inferred).await?;
        plan.decides = true;
        Ok(Self {
            plan: Arc::new(plan),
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
    ) -> io::Result<Rows<2>> {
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
                plan.decides = true;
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
        let nodes = pass.run(hierarchy, names, lexicon.texts()).await?;
        let failing = Output::take(&pass.output.failing[0]).await?;
        self.others(env, &nodes, failing).await
    }
    /// The nodes that were looked at and did not fail. Nothing refers to the shapes that stand for
    /// conditions, so all of them are in the first layer.
    async fn others(
        &self,
        env: &Arc<Env>,
        nodes: &Rows<3>,
        failing: Rows<2>,
    ) -> io::Result<Rows<2>> {
        let roots = &self.conditions.roots;
        let first = roots.first().map_or(0, |(shape, _)| shape.place());
        let mut left: Session = env.sort_few();
        left = left.without(failing);
        let mut rows = nodes.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let nodes: Vec<_> = rows
                .iter()
                .map(|[shape, node, _]| [*shape, *node])
                .collect();
            left.extend(&nodes).await?;
        }
        let mut numbered: Session = env.sort_few();
        let mut rows = left.finish().await?.cursor();
        while let Some(rows) = rows.next().await? {
            let number = |shape: u64| {
                let place = ShapeUse::from_number(shape).place();
                roots[place - first].1 as u64
            };
            // bounded: one block of rows.
            let nodes = rows.iter().map(|[shape, node]| [number(*shape), *node]);
            numbered.extend(&nodes.collect::<Vec<_>>()).await?;
        }
        Ok(numbered.finish().await?)
    }
}
