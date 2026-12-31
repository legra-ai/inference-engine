//! The nodes that conform to the conditions of rules.
use super::{
    Basis, Hierarchy, Plan,
    failure::QueryFailure,
    output::{ResultSession, Rows},
    pass::{Decided, Opening, Pass},
    shape_use::ShapeUse,
};
use crate::{
    engine::{
        id::GraphId,
        store::{Env, Graph, Handle, View, solutions::Statements},
    },
    shacl::Conditions,
};
use sort_governor::{ColumnCursor, ColumnSession};
use std::{collections::HashSet, io, sync::Arc};
use tokio::sync::Mutex;

/// The use of a shape and a node, or the number of a condition and a node.
type Session = ColumnSession<[u64; 2], 2, Env>;

/// The conditions of the rules of a run, ready for its graphs.
pub(crate) struct KnownConditions {
    conditions: Conditions,
    plan: Arc<Plan>,
}
/// The nodes for which conditions hold, sorted by the number of the condition.
pub(in crate::engine::store) struct ConformingNodes(Rows<2>);
impl ConformingNodes {
    /// Those of one condition, once each. A row has its number and a node.
    pub fn of(&self, condition: usize) -> ColumnCursor<[u64; 2], 2, Env> {
        let condition = condition as u64;
        self.0.range([condition, 0]..[condition + 1, 0])
    }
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
    /// Whether the conditions need the graph for queries.
    pub(in crate::engine::store) fn has_queries(&self) -> bool {
        self.plan.has_queries()
    }
    /// The nodes in a view for which some conditions hold.
    pub(in crate::engine::store) async fn conforming(
        &self,
        graph: &mut Graph,
        view: &View,
        hierarchy: &Hierarchy,
        wanted: &[usize],
        queried: Option<Statements>,
    ) -> io::Result<ConformingNodes> {
        let storage = &graph.handle.clone();
        let env = &storage.0.env;
        let lexicon = &storage.0.lexicon;
        let shapes = &self.conditions.shapes;
        let plan = match Plan::represented(lexicon, shapes, graph, view).await? {
            None => self.plan.clone(),
            Some(mut plan) => {
                plan.decides = true;
                Arc::new(plan)
            }
        };
        let classes = graph.classes().filter(|all| all.renames().is_some());
        let roots = self.conditions.roots.iter();
        // bounded: the conditions of one finite rule set.
        let wanted: HashSet<_> = wanted.iter().collect();
        let roots = roots.filter(|(_, condition)| wanted.contains(condition));
        let roots: Vec<_> = roots.map(|(shape, _)| shape.place()).collect();
        let results: Arc<Mutex<ResultSession>> = Arc::new(Mutex::new(env.sort_few()));
        let opening = Opening {
            storage,
            plan,
            graph: GraphId::DEFAULT,
            shapes: Some(&roots),
            statements: view,
            hierarchy,
            classes,
            results,
            queried,
            spellings: None,
        };
        let pass = Box::pin(Pass::open(opening)).await?;
        let decided = pass.decide_targets(&roots).await;
        let decided = decided.map_err(|error| match error.downcast::<QueryFailure>() {
            Ok(failure) => io::Error::other(failure.error(&self.conditions.shapes)),
            Err(error) => error,
        })?;
        self.others(env, decided).await.map(ConformingNodes)
    }
    /// The nodes that were looked at and did not fail. Nothing refers to the shapes that stand for
    /// conditions, so all of them are in the first layer.
    async fn others(&self, env: &Arc<Env>, decided: Decided) -> io::Result<Rows<2>> {
        let roots = &self.conditions.roots;
        let first = roots.first().map_or(0, |(shape, _)| shape.place());
        let mut left: Session = env.sort_few();
        for failing in decided.failing.into_iter().take(1) {
            left = left.without(failing);
        }
        let mut rows = decided.first.cursor();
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
