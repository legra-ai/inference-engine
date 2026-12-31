use super::{
    Basis, Hierarchy, Plan, ShapeResults,
    failure::QueryFailure,
    output::ResultSession,
    pass::{Opening, Pass},
};
use crate::{
    engine::{
        id::GraphId,
        store::{
            Graph, Handle, Stated, View,
            equality::{Classes, ReportSpellings},
            solutions::Statements,
        },
    },
    shacl::{ShapeError, Shapes},
};
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// Checks graphs of a loaded store against shapes, and collects the results.
pub(crate) struct Validator {
    storage: Handle,
    shapes: Arc<Shapes>,
    pub(super) plan: Arc<Plan>,
    hierarchy: Hierarchy,
    results: Arc<Mutex<ResultSession>>,
    /// Why the results are of no use. Nothing is checked after that.
    failed: Mutex<Option<ShapeError>>,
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
            failed: Mutex::new(None),
            hierarchy,
            shapes,
            storage,
        })
    }
    pub fn has_queries(&self) -> bool {
        self.plan.has_queries()
    }
    /// Check the statements of one graph.
    pub async fn validate(&self, graph: &mut Graph, statements: &View) -> io::Result<()> {
        let queried = self.queried(graph, statements).await?;
        self.check(graph.name, statements, self.plan.clone(), None, queried)
            .await
    }
    /// Check a graph with all that was derived from it. Of equal terms it has only the
    /// representative.
    pub async fn validate_closed(&self, graph: &mut Graph, stated: &Stated) -> io::Result<()> {
        let statements = graph.view_of_data(stated).await?;
        let queried = self.queried(graph, &statements).await?;
        let lexicon = &self.storage.0.lexicon;
        let plan = Plan::represented(lexicon, &self.shapes, graph, &statements).await?;
        let plan = plan.map_or_else(|| self.plan.clone(), Arc::new);
        let classes = graph.classes().filter(|all| all.renames().is_some());
        self.check(graph.name, &statements, plan, classes, queried)
            .await
    }
    /// What the queries of the shapes need of a graph.
    async fn queried(&self, graph: &mut Graph, view: &View) -> io::Result<Option<Statements>> {
        if !self.has_queries() {
            return Ok(None);
        }
        Statements::of(graph, view).await.map(Some)
    }
    async fn check(
        &self,
        graph: GraphId,
        statements: &View,
        plan: Arc<Plan>,
        classes: Option<&Classes>,
        queried: Option<Statements>,
    ) -> io::Result<()> {
        if self.failed.lock().await.is_some() {
            return Ok(());
        }
        let spellings = match classes {
            Some(classes) => ReportSpellings::of(&self.storage, classes).await?,
            None => None,
        };
        let opening = Opening {
            storage: &self.storage,
            plan,
            graph,
            shapes: None,
            statements,
            hierarchy: &self.hierarchy,
            classes,
            results: self.results.clone(),
            queried,
            spellings,
        };
        let pass = Box::pin(Pass::open(opening)).await?;
        let Err(error) = pass.report().await else {
            return Ok(());
        };
        let failure = error.downcast::<QueryFailure>()?;
        *self.failed.lock().await = Some(failure.error(&self.shapes));
        Ok(())
    }
    /// What was found in all graphs, or which constraint could not decide.
    pub async fn finish(self) -> io::Result<Result<ShapeResults, ShapeError>> {
        if let Some(error) = self.failed.into_inner() {
            return Ok(Err(error));
        }
        let mut results = self.results.lock().await;
        let empty = results.fork();
        let run = std::mem::replace(&mut *results, empty).finish().await?;
        Ok(Ok(ShapeResults::new(
            self.storage.clone(),
            self.shapes,
            run,
        )))
    }
}
