//! Finite unit fixtures, never a production in-memory scratch implementation.
use super::super::{IdentityBridge, IdentityComparison, IdentityModel};
use crate::{
    entailment::EntailmentTerms,
    graph_analysis::{DatasetSnapshot, GraphNameCursor},
    reasoning::{TripleCursor, TripleSource},
};
use std::{
    fmt::Debug,
    io,
    marker::PhantomData,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
pub trait Key: Copy + Ord + Debug + Send + Sync {
    fn new(id: u16) -> Self;
    fn id(self) -> usize;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Left(pub u16);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Right(pub u16);
impl Key for Left {
    fn new(id: u16) -> Self {
        Self(id)
    }
    fn id(self) -> usize {
        usize::from(self.0)
    }
}
impl Key for Right {
    fn new(id: u16) -> Self {
        Self(id)
    }
    fn id(self) -> usize {
        usize::from(self.0)
    }
}
#[derive(Clone, Debug)]
pub enum Node {
    Fixed(&'static str),
    Blank,
    Triple([u16; 3]),
}
type FixtureGraphs = Vec<(Option<u16>, Vec<[u16; 3]>)>;
#[derive(Clone)]
pub struct Snapshot<K: Key> {
    // bounded: test builder admits at most 64 term keys and 16 graphs of 32 rows.
    pub nodes: Arc<Vec<Node>>,
    pub graphs: Arc<FixtureGraphs>,
    pub cancelled: Arc<AtomicBool>,
    pub fail_eof: bool,
    pub cancel_eof: bool,
    pub eof_reads: Arc<AtomicU64>,
    pub fail_eof_at: Option<u64>,
    pub cancel_eof_at: Option<u64>,
    pub marker: PhantomData<K>,
}
impl<K: Key> Snapshot<K> {
    fn eof(&self) -> io::Result<()> {
        let read = self.eof_reads.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_eof || self.fail_eof_at == Some(read) {
            return Err(io::Error::other("injected EOF error"));
        }
        if self.cancel_eof || self.cancel_eof_at == Some(read) {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
    pub fn new(nodes: Vec<Node>, graphs: Vec<(Option<u16>, Vec<[u16; 3]>)>) -> Self {
        assert!(
            nodes.len() <= 64 && graphs.len() <= 16 && graphs.iter().all(|(_, r)| r.len() <= 32)
        );
        assert_eq!(graphs[0].0, None);
        Self {
            nodes: Arc::new(nodes),
            graphs: Arc::new(graphs),
            cancelled: Arc::new(AtomicBool::new(false)),
            fail_eof: false,
            cancel_eof: false,
            eof_reads: Arc::new(AtomicU64::new(0)),
            fail_eof_at: None,
            cancel_eof_at: None,
            marker: PhantomData,
        }
    }
}
impl<K: Key> EntailmentTerms for Snapshot<K> {
    type Term = K;
    type Error = io::Error;
    async fn is_blank(&self, term: &K) -> io::Result<bool> {
        Ok(matches!(
            self.nodes
                .get(term.id())
                .ok_or_else(|| io::Error::other("key"))?,
            Node::Blank
        ))
    }
    async fn triple_term(&self, term: &K) -> io::Result<Option<[K; 3]>> {
        Ok(
            match self
                .nodes
                .get(term.id())
                .ok_or_else(|| io::Error::other("key"))?
            {
                Node::Triple(p) => Some(p.map(K::new)),
                _ => None,
            },
        )
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}
pub struct Names<K: Key> {
    snapshot: Snapshot<K>,
    next: usize,
}
impl<K: Key> GraphNameCursor for Names<K> {
    type Name = K;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<K>> {
        while self.next < self.snapshot.graphs.len() {
            let name = self.snapshot.graphs[self.next].0;
            self.next += 1;
            if let Some(name) = name {
                return Ok(Some(K::new(name)));
            }
        }
        self.snapshot.eof()?;
        Ok(None)
    }
}
pub struct Graph<K: Key> {
    snapshot: Snapshot<K>,
    index: usize,
}
pub struct Rows<K: Key> {
    snapshot: Snapshot<K>,
    index: usize,
    next: usize,
    pattern: [Option<K>; 3],
}
impl<K: Key> TripleCursor for Rows<K> {
    type Term = K;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[K; 3]>> {
        while let Some(row) = self.snapshot.graphs[self.index].1.get(self.next) {
            self.next += 1;
            let row = row.map(K::new);
            if row
                .iter()
                .zip(self.pattern)
                .all(|(v, p)| p.is_none_or(|p| p == *v))
            {
                return Ok(Some(row));
            }
        }
        self.snapshot.eof()?;
        Ok(None)
    }
}
impl<K: Key> TripleSource for Graph<K> {
    type Term = K;
    type Error = io::Error;
    type Cursor = Rows<K>;
    async fn scan(&self, pattern: [Option<K>; 3]) -> io::Result<Rows<K>> {
        Ok(Rows {
            snapshot: self.snapshot.clone(),
            index: self.index,
            next: 0,
            pattern,
        })
    }
}
impl<K: Key> DatasetSnapshot for Snapshot<K> {
    type GraphName = K;
    type Graph = Graph<K>;
    type Names = Names<K>;
    async fn named_graphs(&self) -> io::Result<Names<K>> {
        Ok(Names {
            snapshot: self.clone(),
            next: 1,
        })
    }
    async fn default_graph(&self) -> io::Result<Graph<K>> {
        Ok(Graph {
            snapshot: self.clone(),
            index: 0,
        })
    }
    async fn named_graph(&self, name: &K) -> io::Result<Option<Graph<K>>> {
        Ok(self
            .graphs
            .iter()
            .position(|(n, _)| *n == Some(name.id() as u16))
            .map(|index| Graph {
                snapshot: self.clone(),
                index,
            }))
    }
}
pub struct Bridge {
    pub left: Snapshot<Left>,
    pub right: Snapshot<Right>,
    pub fail: bool,
    pub overcharge: bool,
}
impl IdentityBridge<Snapshot<Left>, Snapshot<Right>> for Bridge {
    type Error = io::Error;
    async fn source_name_term(&self, n: &Left) -> io::Result<Left> {
        Ok(*n)
    }
    async fn target_name_term(&self, n: &Right) -> io::Result<Right> {
        Ok(*n)
    }
    async fn same_fixed_atomic(
        &self,
        _: IdentityModel,
        l: &Left,
        r: &Right,
        remaining: u64,
    ) -> io::Result<IdentityComparison> {
        if self.fail {
            return Err(io::Error::other("identity final read"));
        }
        let (Node::Fixed(a), Node::Fixed(b)) =
            (&self.left.nodes[l.id()], &self.right.nodes[r.id()])
        else {
            return Err(io::Error::other("not fixed"));
        };
        let bytes = (a.len() + b.len()) as u64;
        if bytes > remaining {
            return Err(io::Error::other("identity byte budget"));
        }
        Ok(IdentityComparison {
            equal: a == b,
            bytes: if self.overcharge {
                remaining + 1
            } else {
                bytes
            },
        })
    }
}
pub fn bridge(left: &Snapshot<Left>, right: &Snapshot<Right>) -> Bridge {
    Bridge {
        left: left.clone(),
        right: right.clone(),
        fail: false,
        overcharge: false,
    }
}
