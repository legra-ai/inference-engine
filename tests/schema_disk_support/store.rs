use super::graph::{self, Graph};
use crate::source_support;
use inference_engine::reasoning::{Inference, Rdf12WitnessStore, ReasoningStore};
use oxigraph::{sparql::SparqlEvaluator, store::Store};
use oxrdf::NamedNode;
use rdf_reasoning::Rdf12ExistentialAxiomId;
use std::{io, sync::Arc};
use tokio::task;

pub async fn freeze(
    db: &Arc<Store>,
    source: &NamedNode,
    destination: &NamedNode,
) -> io::Result<()> {
    let db = db.clone();
    let source = source.clone();
    let destination = destination.clone();
    // Audited async boundary: copy the bounded fixture relation entirely on disk.
    // Every snapshot name is single-use, so later writes cannot change any reader.
    task::spawn_blocking(move || {
        if db
            .contains_named_graph(&destination)
            .map_err(io::Error::other)?
        {
            return Err(io::Error::other("snapshot name reused"));
        }
        SparqlEvaluator::new()
            .parse_update(&format!("COPY GRAPH {source} TO GRAPH {destination}"))
            .map_err(io::Error::other)?
            .on_store(&db)
            .execute()
            .map_err(io::Error::other)
    })
    .await
    .map_err(io::Error::other)?
}

pub struct Scratch {
    pub db: Arc<Store>,
    pub active: NamedNode,
    pub metadata: source_support::Store,
    snapshots: u32,
    writes: u32,
}
impl Scratch {
    pub fn new(db: &Arc<Store>, active: NamedNode, metadata: source_support::Store) -> Self {
        Self {
            db: db.clone(),
            active,
            metadata,
            snapshots: 0,
            writes: 0,
        }
    }
}
impl ReasoningStore for Scratch {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Graph;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        self.metadata.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<Graph> {
        if self.snapshots == 64 {
            return Err(io::Error::other("bounded fixture snapshot count exceeded"));
        }
        self.snapshots += 1;
        let name = graph::name(&format!(
            "{}:snapshot:{}",
            self.active.as_str(),
            self.snapshots
        ));
        freeze(&self.db, &self.active, &name).await?;
        Ok(Graph::new(&self.db, name))
    }
    async fn contains(&mut self, row: &[u64; 3]) -> io::Result<bool> {
        let db = self.db.clone();
        let quad = graph::quad(*row, &self.active);
        // Audited async boundary: one exact native membership read.
        task::spawn_blocking(move || db.contains(&quad).map_err(io::Error::other))
            .await
            .map_err(io::Error::other)?
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        if self.writes == 256 {
            return Err(io::Error::other(
                "bounded fixture consequence count exceeded",
            ));
        }
        let db = self.db.clone();
        let quad = graph::quad(inference.triple, &self.active);
        // Audited async boundary: the selected scratch alone receives this tuple.
        let inserted = task::spawn_blocking(move || -> io::Result<bool> {
            if db.contains(&quad).map_err(io::Error::other)? {
                return Ok(false);
            }
            db.insert(&quad).map_err(io::Error::other)?;
            Ok(true)
        })
        .await
        .map_err(io::Error::other)??;
        if inserted {
            self.writes += 1;
        }
        Ok(inserted)
    }
    fn is_cancelled(&self) -> bool {
        self.metadata.is_cancelled()
    }
}
impl Rdf12WitnessStore for Scratch {
    async fn resolve_existential_blank(&mut self, id: Rdf12ExistentialAxiomId) -> io::Result<u64> {
        // The capped metadata dictionary allocates the scoped blank; facts stay on disk.
        self.metadata.resolve_existential_blank(id).await
    }
}
