//! Small bounded unit fixtures; actual persisted adapters are tested separately.
mod refusal;
mod requirements;
use super::{DatasetSnapshot, GraphNameCursor};
use crate::{
    entailment::EntailmentTerms,
    reasoning::{TripleCursor, TripleSource},
};
use std::{
    future::Future,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Iri,
    Blank,
    Empty,
    Absent,
}
#[derive(Clone)]
pub(super) struct Fixture {
    pub cancelled: Arc<AtomicBool>,
    pub fail_eof: bool,
    pub cancel_eof: bool,
    pub duplicate: bool,
}
impl Fixture {
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            fail_eof: false,
            cancel_eof: false,
            duplicate: false,
        }
    }
}
pub(super) struct Names {
    index: usize,
    fixture: Fixture,
}
impl GraphNameCursor for Names {
    type Name = Name;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<Name>> {
        // bounded: three distinct named graphs, including one empty graph.
        let names = [Name::Iri, Name::Blank, Name::Empty];
        if let Some(name) = names.get(self.index) {
            self.index += 1;
            return Ok(Some(*name));
        }
        if self.fixture.cancel_eof {
            self.fixture.cancelled.store(true, Ordering::SeqCst);
        }
        if self.fixture.fail_eof {
            return Err(io::Error::other("late catalog failure"));
        }
        Ok(None)
    }
}
#[derive(Clone)]
pub(super) struct Graph {
    rows: &'static [[u8; 3]],
    fixture: Fixture,
}
pub(super) struct Rows {
    graph: Graph,
    index: usize,
}
impl TripleSource for Graph {
    type Term = u8;
    type Error = io::Error;
    type Cursor = Rows;
    async fn scan(&self, pattern: [Option<u8>; 3]) -> io::Result<Rows> {
        assert_eq!(pattern, [None, None, None]);
        Ok(Rows {
            graph: self.clone(),
            index: 0,
        })
    }
}
impl TripleCursor for Rows {
    type Term = u8;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u8; 3]>> {
        let physical = if self.graph.fixture.duplicate {
            self.index / 2
        } else {
            self.index
        };
        if let Some(row) = self.graph.rows.get(physical) {
            self.index += 1;
            return Ok(Some(*row));
        }
        if self.graph.fixture.cancel_eof {
            self.graph.fixture.cancelled.store(true, Ordering::SeqCst);
        }
        if self.graph.fixture.fail_eof {
            return Err(io::Error::other("late triple failure"));
        }
        Ok(None)
    }
}
impl EntailmentTerms for Fixture {
    type Term = u8;
    type Error = io::Error;
    async fn is_blank(&self, key: &u8) -> io::Result<bool> {
        Ok(*key == 4)
    }
    async fn triple_term(&self, key: &u8) -> io::Result<Option<[u8; 3]>> {
        Ok((*key == 9).then_some([4, 5, 6]))
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}
impl DatasetSnapshot for Fixture {
    type GraphName = Name;
    type Graph = Graph;
    type Names = Names;
    async fn named_graphs(&self) -> io::Result<Names> {
        Ok(Names {
            index: 0,
            fixture: self.clone(),
        })
    }
    async fn default_graph(&self) -> io::Result<Graph> {
        // bounded: one immutable asserted triple; key9 is a nested triple term.
        Ok(Graph {
            rows: &[[1, 2, 9]],
            fixture: self.clone(),
        })
    }
    async fn named_graph(&self, name: &Name) -> io::Result<Option<Graph>> {
        let rows: &'static [[u8; 3]] = match name {
            Name::Iri => &[[6, 2, 3]],
            Name::Blank => &[[3, 2, 1]],
            Name::Empty => &[],
            Name::Absent => return Ok(None),
        };
        Ok(Some(Graph {
            rows,
            fixture: self.clone(),
        }))
    }
}
pub(super) fn run(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future);
}
pub(super) fn inspector() -> super::GraphInspector {
    use std::num::{NonZeroU32, NonZeroU64};
    super::GraphInspector::new(
        NonZeroU64::new(1000).unwrap(),
        crate::reasoning::OccurrenceLimits::new(
            NonZeroU32::new(8).unwrap(),
            NonZeroU64::new(100).unwrap(),
            NonZeroU64::new(1000).unwrap(),
        ),
    )
}
