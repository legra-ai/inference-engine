//! Finds the shapes and the rules among the statements of the input.
mod described;
mod functions;
mod named_graphs;
mod names;
mod search;
use crate::{
    engine::store::{Handle, run::Run, storage::StoreError, texts::TextReader},
    shacl::{GraphTooLarge, ShapesGraph, vocabulary as v},
};
use named_graphs::{NamedGraphs, Predicates};
use names::{Meanings, Names};
use search::Search;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io,
    sync::Arc,
};

/// The shapes graph that the input has, with its rules.
#[derive(Default)]
pub(crate) struct InputShapes {
    pub graph: ShapesGraph,
    pub hierarchy: Hierarchy,
}
/// Statements whose subclasses count for every graph: those of the graphs that have shapes.
#[derive(Clone, Default)]
pub(crate) struct Hierarchy(pub(in crate::engine::store::validation) Vec<Arc<Run>>);
impl Hierarchy {
    pub(in crate::engine::store) fn runs(&self) -> &[Arc<Run>] {
        &self.0
    }
}

/// Why there is no shapes graph.
#[derive(Debug)]
pub(crate) enum InputShapesError {
    Storage(io::Error),
    TooLarge(GraphTooLarge),
}
impl From<io::Error> for InputShapesError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}
impl From<StoreError> for InputShapesError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error.into())
    }
}
impl From<GraphTooLarge> for InputShapesError {
    fn from(error: GraphTooLarge) -> Self {
        Self::TooLarge(error)
    }
}

impl Handle {
    /// The shapes that the input has in any graph. Everything is loaded, and no graph was
    /// handed out yet. The statements stay where they are.
    pub async fn input_shapes(&self) -> Result<InputShapes, InputShapesError> {
        let names = Names::look_up(self).await?;
        if !names.may_have_shapes(self).await? {
            return Ok(InputShapes::default());
        }
        self.search_shapes(&names, false).await
    }
    /// The same for an input that is only for shapes. The shapes graph has the subclasses too,
    /// as this store does not stay.
    pub async fn only_shapes(&self) -> Result<ShapesGraph, InputShapesError> {
        let names = Names::look_up(self).await?;
        Ok(self.search_shapes(&names, true).await?.graph)
    }
    async fn search_shapes(
        &self,
        names: &Names,
        with_subclasses: bool,
    ) -> Result<InputShapes, InputShapesError> {
        let env = &self.0.env;
        let (default, quads) = {
            let mut loaded = self.0.loaded.lock().await;
            let quads = loaded.quads.single(env).await?.cloned();
            (loaded.default.view().runs(), quads)
        };
        let mut meanings = Meanings {
            known: HashMap::new(),
            texts: TextReader::new(self.0.lexicon.texts()),
        };
        let mut hierarchy = Vec::new();
        let mut runs = default.clone();
        if let Some(quads) = &quads {
            let named = NamedGraphs::read(env, quads, names, &mut meanings).await?;
            runs.push(Run::new(named.statements));
            hierarchy.push(Run::new(named.subclasses));
        }
        if Predicates::find(&default, names, &mut meanings)
            .await?
            .has_shapes
        {
            hierarchy.extend(default);
        }
        let predicates = Predicates::find(&runs, names, &mut meanings).await?;
        let mut search = Search {
            env,
            names,
            runs,
            quads,
            found: BTreeSet::new(),
            shapes: HashSet::new(),
            described: Vec::new(),
        };
        search.collect(&predicates).await?;
        if with_subclasses && let Some(below) = names.get(v::SUBCLASS) {
            search.statements(below, None, |_, _| true).await?;
        }
        search.look_for_undescribed().await?;
        Ok(InputShapes {
            graph: search.graph(self).await?,
            hierarchy: Hierarchy(hierarchy),
        })
    }
}
