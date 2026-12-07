//! Fixed fixture vocabulary and an owned read-only persisted dataset epoch.
mod cursor;
use cursor::{Names, Rows};
use inference_engine::{
    entailment::EntailmentTerms, graph_analysis::DatasetSnapshot, reasoning::TripleSource,
};
use oxigraph::store::Store;
use oxrdf::{BlankNode, GraphName, Literal, NamedNode, NamedOrBlankNode, Quad, Term, Triple};
use std::{
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{fs, task};

pub fn named(value: &str) -> NamedNode {
    NamedNode::new(value).unwrap()
}
pub fn selected() -> NamedOrBlankNode {
    named("urn:graph:selected").into()
}
pub fn empty() -> NamedOrBlankNode {
    named("urn:graph:empty").into()
}
pub fn blank() -> NamedOrBlankNode {
    BlankNode::new("graph-blank").unwrap().into()
}

// bounded: nine term keys, each a fixture term of fixed size and nesting depth.
pub fn term(key: u8) -> io::Result<Term> {
    Ok(match key {
        1 => named("urn:term:subject").into(),
        2 => named("urn:term:predicate").into(),
        3 => named("urn:term:object").into(),
        4 => BlankNode::new("nested-blank").unwrap().into(),
        5 => named("urn:term:inner-predicate").into(),
        6 => named("urn:term:inner-object").into(),
        7 => Literal::new_typed_literal("fixture", named("urn:term:datatype")).into(),
        8 => named("urn:term:datatype").into(),
        9 => Triple::new(
            BlankNode::new("nested-blank").unwrap(),
            named("urn:term:inner-predicate"),
            named("urn:term:inner-object"),
        )
        .into(),
        _ => return Err(io::Error::other("undeclared disk fixture key")),
    })
}
pub fn key(value: &Term) -> io::Result<u8> {
    for key in [1, 2, 3, 4, 5, 6, 7, 8, 9] {
        if &term(key)? == value {
            return Ok(key);
        }
    }
    Err(io::Error::other(
        "term outside fixed persisted fixture domain",
    ))
}
fn quad(row: [u8; 3], graph: GraphName) -> io::Result<Quad> {
    Ok(Quad::new(
        NamedOrBlankNode::try_from(term(row[0])?).map_err(io::Error::other)?,
        NamedNode::try_from(term(row[1])?).map_err(io::Error::other)?,
        term(row[2])?,
        graph,
    ))
}
#[derive(Clone, Copy)]
pub enum Fault {
    None,
    ErrorAtEof,
    CancelAtEof,
}
impl Fault {
    pub fn eof(self, cancelled: &AtomicBool) -> io::Result<()> {
        match self {
            Self::None => Ok(()),
            Self::ErrorAtEof => Err(io::Error::other(
                "injected late read failure after actual disk rows",
            )),
            Self::CancelAtEof => {
                cancelled.store(true, Ordering::SeqCst);
                Ok(())
            }
        }
    }
}
pub struct Snapshot {
    store: Arc<Store>,
    cancelled: Arc<AtomicBool>,
    fault: Fault,
}
impl Snapshot {
    pub async fn create(path: &Path) -> io::Result<()> {
        fs::create_dir(path).await?;
        let path = path.to_owned();
        // Audited async boundary: actual RocksDB create/write/flush/close.
        task::spawn_blocking(move || {
            let db = Store::open(path).map_err(io::Error::other)?;
            db.insert_named_graph(empty().as_ref())
                .map_err(io::Error::other)?;
            for (row, graph) in [
                ([1, 2, 9], GraphName::DefaultGraph),
                ([6, 2, 3], selected().into()),
                ([6, 2, 7], selected().into()),
                ([3, 2, 1], blank().into()),
            ] {
                db.insert(quad(row, graph)?.as_ref())
                    .map_err(io::Error::other)?;
            }
            db.flush().map_err(io::Error::other)?;
            drop(db);
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }
    pub async fn open(path: &Path, fault: Fault) -> io::Result<Self> {
        let path = path.to_owned();
        // Audited async boundary: reopen the persisted RocksDB relation.
        let store = task::spawn_blocking(move || Store::open(path))
            .await
            .map_err(io::Error::other)?
            .map_err(io::Error::other)?;
        Ok(Self {
            store: Arc::new(store),
            cancelled: Arc::new(AtomicBool::new(false)),
            fault,
        })
    }
    pub async fn close(self) -> io::Result<()> {
        // Audited async boundary: final flush/drop can perform native filesystem I/O.
        task::spawn_blocking(move || {
            assert_eq!(
                Arc::strong_count(&self.store),
                1,
                "a reader escaped the fixture epoch"
            );
            self.store.flush().map_err(io::Error::other)?;
            drop(self);
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }
}
impl EntailmentTerms for Snapshot {
    type Term = u8;
    type Error = io::Error;
    async fn is_blank(&self, key: &u8) -> io::Result<bool> {
        Ok(matches!(term(*key)?, Term::BlankNode(_)))
    }
    async fn triple_term(&self, key: &u8) -> io::Result<Option<[u8; 3]>> {
        term(*key)?;
        Ok((*key == 9).then_some([4, 5, 6]))
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}
#[derive(Clone)]
pub struct Graph {
    store: Arc<Store>,
    name: GraphName,
    fault: Fault,
    cancelled: Arc<AtomicBool>,
}
impl DatasetSnapshot for Snapshot {
    type GraphName = NamedOrBlankNode;
    type Graph = Graph;
    type Names = Names;
    async fn named_graphs(&self) -> io::Result<Names> {
        let store = self.store.clone();
        let owner = store.clone();
        // Audited async boundary: open one native catalog snapshot without collecting it.
        let iter = task::spawn_blocking(move || store.named_graphs())
            .await
            .map_err(io::Error::other)?;
        Ok(Names::new(iter, owner, self.fault, self.cancelled.clone()))
    }
    async fn default_graph(&self) -> io::Result<Graph> {
        Ok(Graph {
            store: self.store.clone(),
            name: GraphName::DefaultGraph,
            fault: self.fault,
            cancelled: self.cancelled.clone(),
        })
    }
    async fn named_graph(&self, name: &NamedOrBlankNode) -> io::Result<Option<Graph>> {
        let store = self.store.clone();
        let name = name.clone();
        let probe = name.clone();
        // Audited async boundary: indexed graph-existence lookup includes empty graphs.
        let exists = task::spawn_blocking(move || store.contains_named_graph(probe.as_ref()))
            .await
            .map_err(io::Error::other)?
            .map_err(io::Error::other)?;
        Ok(exists.then(|| Graph {
            store: self.store.clone(),
            name: name.into(),
            fault: self.fault,
            cancelled: self.cancelled.clone(),
        }))
    }
}
impl TripleSource for Graph {
    type Term = u8;
    type Error = io::Error;
    type Cursor = Rows;
    async fn scan(&self, pattern: [Option<u8>; 3]) -> io::Result<Rows> {
        let graph = self.clone();
        // Audited async boundary: open an exact native selected-graph scan/probe.
        task::spawn_blocking(move || Rows::open(graph, pattern))
            .await
            .map_err(io::Error::other)?
    }
}
