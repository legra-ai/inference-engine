// bounded: all Vec-backed fixture relations are asserted <=16 rows and <=17 graphs.
use super::super::*;
use crate::reasoning::{TripleCursor, TripleSource};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
#[derive(Clone)]
pub struct Graph {
    rows: Vec<[u8; 3]>,
    fail_eof: bool,
}
pub struct Rows {
    rows: std::vec::IntoIter<[u8; 3]>,
    fail_eof: bool,
}
impl TripleCursor for Rows {
    type Term = u8;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u8; 3]>> {
        match self.rows.next() {
            Some(row) => Ok(Some(row)),
            None if self.fail_eof => Err(io::Error::other("late triple EOF")),
            None => Ok(None),
        }
    }
}
impl TripleSource for Graph {
    type Term = u8;
    type Error = io::Error;
    type Cursor = Rows;
    async fn scan(&self, _: [Option<u8>; 3]) -> io::Result<Rows> {
        Ok(Rows {
            rows: self.rows.clone().into_iter(),
            fail_eof: self.fail_eof,
        })
    }
}
pub struct Input {
    default: Graph,
    named: Vec<(u8, Graph)>,
    pub fail_eof: bool,
    pub cancel_eof: bool,
    cancel: Arc<AtomicBool>,
}
impl Input {
    pub fn cancellation_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
    pub fn fail_default_eof(&mut self) {
        self.default.fail_eof = true;
    }
    pub fn new(default: &[[u8; 3]], named: &[(u8, &[[u8; 3]])]) -> Self {
        assert!(
            default.len() <= 16 && named.len() <= 16 && named.iter().all(|(_, r)| r.len() <= 16)
        );
        Self {
            default: Graph {
                rows: default.to_vec(),
                fail_eof: false,
            },
            named: named
                .iter()
                .map(|(n, r)| {
                    (
                        *n,
                        Graph {
                            rows: r.to_vec(),
                            fail_eof: false,
                        },
                    )
                })
                .collect(),
            fail_eof: false,
            cancel_eof: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}
pub struct Declarations {
    items: std::vec::IntoIter<(u8, Graph)>,
    fail: bool,
    cancel_eof: bool,
    cancel: Arc<AtomicBool>,
}
impl GraphDeclarationCursor for Declarations {
    type Name = u8;
    type Graph = Graph;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<(u8, Graph)>> {
        if let Some(x) = self.items.next() {
            return Ok(Some(x));
        }
        if self.cancel_eof {
            self.cancel.store(true, Ordering::SeqCst)
        }
        if self.fail {
            return Err(io::Error::other("late catalog"));
        }
        Ok(None)
    }
}
impl DatasetDeclarations for Input {
    type Name = u8;
    type Term = u8;
    type Graph = Graph;
    type Cursor = Declarations;
    type Error = io::Error;
    async fn default_graph(&self) -> io::Result<Graph> {
        Ok(self.default.clone())
    }
    async fn named_graphs(&self) -> io::Result<Declarations> {
        Ok(Declarations {
            items: self.named.clone().into_iter(),
            fail: self.fail_eof,
            cancel_eof: self.cancel_eof,
            cancel: self.cancel.clone(),
        })
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}
pub struct Stored {
    name: Option<u8>,
    pub triples: Vec<([u8; 3], u64)>,
    count: u64,
}
pub struct Store {
    pub graphs: Vec<Stored>,
    pub begun: bool,
    pub sealed: bool,
    pub aborted: bool,
    pub fail_seal: bool,
    pub fail_abort: bool,
    pub cancel_on_seal: Option<Arc<AtomicBool>>,
    pub fail_at: usize,
    pub calls: usize,
    poisoned: bool,
}
impl Store {
    fn operation(&mut self) -> io::Result<()> {
        assert!(!self.poisoned, "operation after poisoned attempt");
        self.calls += 1;
        if self.calls == self.fail_at {
            self.poisoned = true;
            return Err(io::Error::other("injected index failure"));
        }
        Ok(())
    }
    pub fn new() -> Self {
        Self {
            graphs: Vec::new(),
            begun: false,
            sealed: false,
            aborted: false,
            fail_seal: false,
            fail_abort: false,
            cancel_on_seal: None,
            fail_at: usize::MAX,
            calls: 0,
            poisoned: false,
        }
    }
}
impl DatasetSetStore<u8, u8> for Store {
    type Slot = usize;
    type Candidate = u8;
    type Error = io::Error;
    async fn begin(&mut self) -> io::Result<()> {
        self.operation()?;
        self.graphs.clear();
        self.begun = true;
        Ok(())
    }
    async fn entry(&mut self, name: Option<&u8>) -> io::Result<GraphEntry<usize>> {
        self.operation()?;
        if let Some((slot, g)) = self
            .graphs
            .iter()
            .enumerate()
            .find(|(_, g)| g.name == name.copied())
        {
            return Ok(GraphEntry {
                slot,
                is_new: false,
                unique_triples: g.count,
            });
        }
        let slot = self.graphs.len();
        assert!(slot < 17);
        self.graphs.push(Stored {
            name: name.copied(),
            triples: Vec::new(),
            count: 0,
        });
        Ok(GraphEntry {
            slot,
            is_new: true,
            unique_triples: 0,
        })
    }
    async fn insert(&mut self, slot: &usize, t: &[u8; 3]) -> io::Result<bool> {
        self.operation()?;
        let g = &mut self.graphs[*slot];
        if g.triples.iter().any(|(x, _)| x == t) {
            return Ok(false);
        }
        assert!(g.triples.len() < 16);
        g.triples.push((*t, 0));
        Ok(true)
    }
    async fn seal_graph(&mut self, slot: &usize, count: u64) -> io::Result<()> {
        self.operation()?;
        self.graphs[*slot].count = count;
        Ok(())
    }
    async fn mark(&mut self, slot: &usize, epoch: u64, t: &[u8; 3]) -> io::Result<MemberMark> {
        self.operation()?;
        let Some((_, mark)) = self.graphs[*slot].triples.iter_mut().find(|(x, _)| x == t) else {
            return Ok(MemberMark::Absent);
        };
        if *mark == epoch {
            return Ok(MemberMark::Repeated);
        }
        *mark = epoch;
        Ok(MemberMark::First)
    }
    async fn seal(&mut self) -> io::Result<u8> {
        self.operation()?;
        if self.fail_seal {
            return Err(io::Error::other("seal"));
        }
        self.sealed = true;
        if let Some(flag) = &self.cancel_on_seal {
            flag.store(true, Ordering::SeqCst);
        }
        Ok(1)
    }
    async fn abort(&mut self) -> io::Result<()> {
        self.sealed = false;
        self.aborted = true;
        if self.fail_abort {
            return Err(io::Error::other("abort"));
        }
        Ok(())
    }
}
