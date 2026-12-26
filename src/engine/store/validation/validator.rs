use super::{
    Basis, Hierarchy, Plan, ShapeResults,
    output::ResultSession,
    pass::{Opening, Pass},
};
use crate::{
    engine::{
        id::GraphId,
        store::{Graph, Handle, Stated, View, equality::Classes},
    },
    shacl::Shapes,
};
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// Checks graphs of a loaded store against shapes, and collects the results.
pub(crate) struct Validator {
    storage: Handle,
    shapes: Arc<Shapes>,
    plan: Arc<Plan>,
    hierarchy: Hierarchy,
    results: Arc<Mutex<ResultSession>>,
}
impl Validator {
    /// Prepare the shapes. All data is loaded. The subclasses of the hierarchy count in
    /// addition to those of the shapes and of each graph.
    pub async fn new(
        storage: Handle,
        shapes: Arc<Shapes>,
        hierarchy: Hierarchy,
        basis: Basis,
    ) -> io::Result<Self> {
        let lexicon = &storage.0.lexicon;
        Pass::names(lexicon).await?;
        Ok(Self {
            plan: Arc::new(Plan::new(lexicon, &shapes, basis).await?),
            results: Arc::new(Mutex::new(storage.0.env.sort_few())),
            hierarchy,
            shapes,
            storage,
        })
    }
    /// Check the statements of one graph.
    pub async fn validate(&self, graph: GraphId, statements: &View) -> io::Result<()> {
        self.check(graph, statements, self.plan.clone(), None).await
    }
    /// Check a graph with all that was derived from it. Of equal terms it has only the
    /// representative.
    pub async fn validate_closed(&self, graph: &mut Graph, stated: &Stated) -> io::Result<()> {
        let statements = graph.view_of_data(stated).await?;
        let classes = graph
            .classes()
            .filter(|classes| classes.renames().is_some());
        let Some(classes) = classes else {
            return self.validate(graph.name, &statements).await;
        };
        let lexicon = &self.storage.0.lexicon;
        let plan = Plan::represented(lexicon, &self.shapes, classes).await?;
        self.check(graph.name, &statements, Arc::new(plan), Some(classes))
            .await
    }
    async fn check(
        &self,
        graph: GraphId,
        statements: &View,
        plan: Arc<Plan>,
        classes: Option<&Classes>,
    ) -> io::Result<()> {
        let opening = Opening {
            storage: &self.storage,
            plan,
            graph,
            statements,
            hierarchy: &self.hierarchy,
            classes,
            only: None,
            results: self.results.clone(),
        };
        Pass::open(opening).await?.run().await?;
        Ok(())
    }
    /// What was found in all graphs.
    pub async fn finish(self) -> io::Result<ShapeResults> {
        let mut results = self.results.lock().await;
        let empty = results.fork();
        let run = std::mem::replace(&mut *results, empty).finish().await?;
        Ok(ShapeResults::new(self.storage.clone(), self.shapes, run))
    }
}
