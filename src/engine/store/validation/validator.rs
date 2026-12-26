use super::{
    Basis, Hierarchy, Output, Plan, ShapeResults, instances::Instances, output::ResultSession,
    pass::Pass,
};
use crate::{
    engine::{
        id::{GraphId, Id},
        store::{Handle, View},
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
    /// `rdf:type` and `rdfs:subClassOf`.
    names: [Id; 2],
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
        const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
        let lexicon = &storage.0.lexicon;
        let names = [
            lexicon.resolve_iri(TYPE).await?,
            lexicon.resolve_iri(SUBCLASS).await?,
        ];
        Ok(Self {
            plan: Arc::new(Plan::new(lexicon, &shapes, basis).await?),
            results: Arc::new(Mutex::new(storage.0.env.sort_few())),
            names,
            hierarchy,
            shapes,
            storage,
        })
    }
    /// Check the statements of one graph.
    pub async fn validate(&self, graph: GraphId, statements: &View) -> io::Result<()> {
        let env = &self.storage.0.env;
        let pass = Arc::new(Pass {
            env: env.clone(),
            plan: self.plan.clone(),
            graph: graph.name().map_or(0, Id::number),
            runs: statements.runs(),
            output: Output::new(env, &self.plan, &self.results),
        });
        let instances =
            Instances::find(env, &pass.runs, &self.hierarchy, &self.plan, self.names).await?;
        pass.aim(&instances).await?;
        for layer in 0..self.plan.layers.len() {
            pass.check(layer).await?;
        }
        pass.test_classes(&instances).await?;
        pass.test_values(self.storage.0.lexicon.texts()).await
    }
    /// What was found in all graphs.
    pub async fn finish(self) -> io::Result<ShapeResults> {
        let mut results = self.results.lock().await;
        let empty = results.fork();
        let run = std::mem::replace(&mut *results, empty).finish().await?;
        Ok(ShapeResults::new(self.storage.clone(), self.shapes, run))
    }
}
