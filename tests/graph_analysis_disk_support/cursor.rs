//! Each native cursor advances at most one persisted row per asynchronous call.
use super::{Fault, Graph, key, term};
use inference_engine::{graph_analysis::GraphNameCursor, reasoning::TripleCursor};
use oxigraph::store::{GraphNameIter, QuadIter, Store};
use oxrdf::{NamedNode, NamedOrBlankNode};
use std::{
    io,
    sync::{Arc, atomic::AtomicBool},
};
use tokio::task;

pub struct Names {
    iter: Option<GraphNameIter<'static>>,
    _owner: Arc<Store>,
    fault: Fault,
    cancelled: Arc<AtomicBool>,
}
impl Names {
    pub fn new(
        iter: GraphNameIter<'static>,
        owner: Arc<Store>,
        fault: Fault,
        cancelled: Arc<AtomicBool>,
    ) -> Self {
        Self {
            iter: Some(iter),
            _owner: owner,
            fault,
            cancelled,
        }
    }
}
impl GraphNameCursor for Names {
    type Name = NamedOrBlankNode;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<NamedOrBlankNode>> {
        let mut iter = self.iter.take().expect("exclusive native catalog read");
        // Audited async boundary: exactly one native catalog row, never collect.
        let (iter, row) = task::spawn_blocking(move || {
            let row = iter.next();
            (iter, row)
        })
        .await
        .map_err(io::Error::other)?;
        self.iter = Some(iter);
        let row = row.transpose().map_err(io::Error::other)?;
        if row.is_none() {
            self.fault.eof(&self.cancelled)?;
        }
        Ok(row)
    }
}
pub struct Rows {
    iter: Option<QuadIter<'static>>,
    graph: Graph,
    pattern: [Option<u8>; 3],
}
impl Rows {
    pub fn open(graph: Graph, pattern: [Option<u8>; 3]) -> io::Result<Self> {
        let subject = pattern[0]
            .map(term)
            .transpose()?
            .map(NamedOrBlankNode::try_from)
            .transpose()
            .map_err(io::Error::other)?;
        let predicate = pattern[1]
            .map(term)
            .transpose()?
            .map(NamedNode::try_from)
            .transpose()
            .map_err(io::Error::other)?;
        let object = pattern[2].map(term).transpose()?;
        let iter = graph.store.quads_for_pattern(
            subject.as_ref().map(NamedOrBlankNode::as_ref),
            predicate.as_ref().map(NamedNode::as_ref),
            object.as_ref().map(oxrdf::Term::as_ref),
            Some(graph.name.as_ref()),
        );
        Ok(Self {
            iter: Some(iter),
            graph,
            pattern,
        })
    }
}
impl TripleCursor for Rows {
    type Term = u8;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u8; 3]>> {
        let mut iter = self.iter.take().expect("exclusive native triple read");
        // Audited async boundary: exactly one native persisted quad.
        let (iter, row) = task::spawn_blocking(move || {
            let row = iter.next();
            (iter, row)
        })
        .await
        .map_err(io::Error::other)?;
        self.iter = Some(iter);
        let Some(row) = row else {
            self.graph.fault.eof(&self.graph.cancelled)?;
            return Ok(None);
        };
        let row = row.map_err(io::Error::other)?;
        if row.graph_name != self.graph.name {
            return Err(io::Error::other("native graph isolation violation"));
        }
        let row = [
            key(&row.subject.into())?,
            key(&row.predicate.into())?,
            key(&row.object)?,
        ];
        if self
            .pattern
            .iter()
            .zip(row)
            .any(|(expected, actual)| expected.is_some_and(|key| key != actual))
        {
            return Err(io::Error::other("native exact probe violation"));
        }
        Ok(Some(row))
    }
}
