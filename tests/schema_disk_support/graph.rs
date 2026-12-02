use inference_engine::reasoning::{TripleCursor, TripleSource};
use oxigraph::store::{QuadIter, Store};
use oxrdf::{GraphName, GraphNameRef, NamedNode, Term};
use std::{io, sync::Arc};
use tokio::task;

/// Exact shared u64 keys are encoded as legal backing RDF nodes, including keys
/// for generalized tuples. This is a small test relation, not a production RDF mapper.
pub fn node(key: u64) -> NamedNode {
    NamedNode::new(format!("urn:schema-key:{key}")).unwrap()
}
fn key(term: &Term) -> io::Result<u64> {
    let Term::NamedNode(term) = term else {
        return Err(io::Error::other("non-key backing term"));
    };
    let text = term
        .as_str()
        .strip_prefix("urn:schema-key:")
        .ok_or_else(|| io::Error::other("foreign key namespace"))?;
    let key = text.parse::<u64>().map_err(io::Error::other)?;
    if node(key) != *term {
        return Err(io::Error::other("noncanonical backing key"));
    }
    Ok(key)
}
pub struct Graph {
    pub db: Arc<Store>,
    pub name: NamedNode,
}
impl Graph {
    pub fn new(db: &Arc<Store>, name: NamedNode) -> Self {
        Self {
            db: db.clone(),
            name,
        }
    }
}
pub struct Cursor {
    iter: Option<QuadIter<'static>>,
    graph: NamedNode,
    pattern: [Option<u64>; 3],
    _db: Arc<Store>,
}
impl TripleSource for Graph {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Cursor> {
        let db = self.db.clone();
        let graph = self.name.clone();
        // Audited async boundary: native indexed reads can perform filesystem I/O.
        task::spawn_blocking(move || {
            let nodes = pattern.map(|p| p.map(node));
            let iter = db.quads_for_pattern(
                nodes[0].as_ref().map(|n| n.as_ref().into()),
                nodes[1].as_ref().map(NamedNode::as_ref),
                nodes[2].as_ref().map(|n| n.as_ref().into()),
                Some(GraphNameRef::NamedNode(graph.as_ref())),
            );
            Ok(Cursor {
                iter: Some(iter),
                graph,
                pattern,
                _db: db,
            })
        })
        .await
        .map_err(io::Error::other)?
    }
}
impl TripleCursor for Cursor {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        let mut iter = self.iter.take().expect("one exclusive cursor read");
        // Audited async boundary: fetch only one backing tuple per call.
        let (iter, row) = task::spawn_blocking(move || {
            let row = iter.next();
            (iter, row)
        })
        .await
        .map_err(io::Error::other)?;
        self.iter = Some(iter);
        let Some(row) = row else { return Ok(None) };
        let row = row.map_err(io::Error::other)?;
        if row.graph_name != GraphName::NamedNode(self.graph.clone()) {
            return Err(io::Error::other("wrong backing graph"));
        }
        let result = [
            key(&row.subject.into())?,
            key(&Term::NamedNode(row.predicate))?,
            key(&row.object)?,
        ];
        if self
            .pattern
            .iter()
            .zip(result)
            .any(|(p, t)| p.is_some_and(|p| p != t))
        {
            return Err(io::Error::other("native probe mismatch"));
        }
        Ok(Some(result))
    }
}

pub fn count(db: &Store, graph: &NamedNode) -> io::Result<usize> {
    let mut count = 0;
    for row in db.quads_for_pattern(
        None,
        None,
        None,
        Some(GraphNameRef::NamedNode(graph.as_ref())),
    ) {
        row.map_err(io::Error::other)?;
        count += 1;
    }
    Ok(count)
}
pub fn name(value: &str) -> NamedNode {
    NamedNode::new(value).unwrap()
}
pub fn quad(row: [u64; 3], graph: &NamedNode) -> oxrdf::Quad {
    let [s, p, o] = row.map(node);
    oxrdf::Quad::new(s, p, o, GraphName::NamedNode(graph.clone()))
}
