//! Finds the metadata of earlier runs in the input.
use super::{name::RunId, vocab::prov};
use crate::{
    cli::{
        id::{GraphId, Id, TermClass},
        source::Store,
    },
    reasoning::{ReasoningStore, TripleCursor, TripleSource},
};
use oxrdf::vocab::rdf;
use std::io;

/// The runs whose metadata graphs the input contains.
///
/// Such a graph names a run of type `prov:Activity`, and its own name is the one
/// derived from that run. No other graph has such a name by accident, so ordinary
/// provenance data is still input.
#[derive(Default)]
pub(in crate::cli) struct EarlierRuns {
    // bounded: MAXIMUM runs.
    pub runs: Vec<RunId>,
}
impl EarlierRuns {
    /// Runs that this run refers to. Graphs beyond them are recognized all the same.
    const MAXIMUM: usize = 1024;

    /// Whether the graph holds the metadata of an earlier run.
    pub async fn recognize(&mut self, store: &mut Store) -> io::Result<bool> {
        let Some(name) = store.graph.name().filter(|n| n.class() == TermClass::Iri) else {
            return Ok(false);
        };
        let name = store.storage.text(name).await?;
        if !name.starts_with("<urn:uuid:") {
            return Ok(false);
        }
        let typed = [
            None,
            Some(store.resolve_iri(rdf::TYPE.as_str()).await?),
            Some(store.resolve_iri(prov::ACTIVITY.as_str()).await?),
        ];
        let mut activities = store.snapshot().await?.scan(typed).await?;
        while let Some([activity, _, _]) = activities.next().await? {
            let activity = store.storage.text(activity).await?;
            let run = activity
                .strip_prefix('<')
                .and_then(|iri| iri.strip_suffix('>'))
                .and_then(RunId::from_iri);
            let Some(run) = run.filter(|run| run.graph().to_string() == name) else {
                continue;
            };
            if self.runs.len() < Self::MAXIMUM {
                self.runs.push(run);
            }
            return Ok(true);
        }
        Ok(false)
    }
    /// Write a recognized graph to an output that omits the other assertions.
    pub async fn publish(store: &mut Store) -> io::Result<()> {
        let graph: GraphId = store.graph;
        let mut rows = store.snapshot().await?.scan([None; 3]).await?;
        while let Some(row) = rows.next().await? {
            let row: [Id; 3] = row;
            store.storage.publish(graph, row).await?;
        }
        Ok(())
    }
}
