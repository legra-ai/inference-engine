//! Immutable persisted declarations retain boundaries and exact native identity.
use super::disk::{Db, SOURCE_NAMES, SOURCE_ROWS, error};
use super::{Case, Fault};
use inference_engine::{
    graph_analysis::admission::{DatasetDeclarations, GraphDeclarationCursor},
    reasoning::{TripleCursor, TripleSource},
};
use redb::{ReadableDatabase, ReadableTable};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Test-fixture dictionary key: one checked exact identity domain, not value equality.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Term(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Name(pub u64);
#[derive(Clone)]
pub struct Source {
    pub db: Db,
    pub cancelled: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub fault: Fault,
}
pub struct Graph {
    source: Source,
    declaration: u64,
}
pub struct Rows {
    graph: Graph,
    next: u64,
    pattern: [Option<Term>; 3],
}
pub struct Names {
    source: Source,
    next: u64,
}
impl TripleSource for Graph {
    type Term = Term;
    type Error = io::Error;
    type Cursor = Rows;
    async fn scan(&self, pattern: [Option<Term>; 3]) -> io::Result<Rows> {
        Ok(Rows {
            graph: Graph {
                source: self.source.clone(),
                declaration: self.declaration,
            },
            next: 0,
            pattern,
        })
    }
}
impl TripleCursor for Rows {
    type Term = Term;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[Term; 3]>> {
        loop {
            let id = self.graph.declaration;
            let at = self.next;
            if id == 0 && at >= 2 && self.graph.source.fault == Fault::PendingGraph {
                self.graph.source.paused.store(true, Ordering::SeqCst);
                std::future::pending::<()>().await;
            }
            let row = self
                .graph
                .source
                .db
                .operation(move |db| {
                    let tx = db.begin_read().map_err(error)?;
                    let table = tx.open_table(SOURCE_ROWS).map_err(error)?;
                    table
                        .range((id, at)..=(id, u64::MAX))
                        .map_err(error)?
                        .next()
                        .transpose()
                        .map_err(error)
                        .map(|v| v.map(|(k, t)| (k.value().1, t.value())))
                })
                .await?;
            if let Some((at, (s, p, o))) = row {
                self.next = at + 1;
                let triple = [Term(s), Term(p), Term(o)];
                if self
                    .pattern
                    .iter()
                    .zip(triple.iter())
                    .all(|(p, t)| p.as_ref().is_none_or(|p| p == t))
                {
                    return Ok(Some(triple));
                }
                continue;
            }
            if id == 0 && self.graph.source.fault == Fault::GraphEof {
                return Err(io::Error::other("late source graph EOF I/O"));
            }
            return Ok(None);
        }
    }
}
impl GraphDeclarationCursor for Names {
    type Name = Name;
    type Graph = Graph;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<(Name, Graph)>> {
        let at = self.next;
        let row = self
            .source
            .db
            .operation(move |db| {
                let tx = db.begin_read().map_err(error)?;
                let table = tx.open_table(SOURCE_NAMES).map_err(error)?;
                table
                    .range(at..)
                    .map_err(error)?
                    .next()
                    .transpose()
                    .map_err(error)
                    .map(|v| v.map(|(k, n)| (k.value(), n.value())))
            })
            .await?;
        if let Some((id, name)) = row {
            self.next = id + 1;
            return Ok(Some((
                Name(name),
                Graph {
                    source: self.source.clone(),
                    declaration: id,
                },
            )));
        }
        match self.source.fault {
            Fault::CatalogEof => return Err(io::Error::other("late source declaration EOF I/O")),
            Fault::CancelEof => self.source.cancelled.store(true, Ordering::SeqCst),
            _ => {}
        }
        Ok(None)
    }
}
impl DatasetDeclarations for Source {
    type Name = Name;
    type Term = Term;
    type Graph = Graph;
    type Cursor = Names;
    type Error = io::Error;
    async fn default_graph(&self) -> io::Result<Graph> {
        Ok(Graph {
            source: self.clone(),
            declaration: 0,
        })
    }
    async fn named_graphs(&self) -> io::Result<Names> {
        Ok(Names {
            source: self.clone(),
            next: 1,
        })
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}
pub async fn populate(db: &Db, case: Case) -> io::Result<()> {
    db.operation(move |db| {
        let tx = db.begin_write().map_err(error)?;
        {
            let mut names = tx.open_table(SOURCE_NAMES).map_err(error)?;
            // bounded: exactly four finite test declarations; duplicate name is independent.
            for (decl, name) in [(1, 7), (2, 7), (3, 0), (4, 9)] {
                names.insert(decl, name).map_err(error)?;
            }
        }
        tx.commit().map_err(error)?;
        // Each source record is independently committed; no graph-sized transaction buffer.
        for decl in 0..4_u64 {
            let rows = match (case, decl) {
                (_, 0) => 8,
                (Case::Subset, 2) => 7,
                (Case::EmptyConflict, 2) | (Case::EmptyFirst, 1) => 0,
                _ => 16,
            };
            for at in 0..rows {
                let value = if decl == 0 {
                    (at / 2) % 4
                } else if decl == 2 {
                    7 - (at / 2) % 8
                } else {
                    (at / 2) % 8
                };
                let value = if case == Case::Renamed && decl == 2 {
                    value + 1000
                } else {
                    value
                };
                let value = if case == Case::Foreign && decl == 2 && at == 0 {
                    999
                } else {
                    value
                };
                let tx = db.begin_write().map_err(error)?;
                tx.open_table(SOURCE_ROWS)
                    .map_err(error)?
                    .insert((decl, at), (value, 100, 200))
                    .map_err(error)?;
                tx.commit().map_err(error)?;
            }
        }
        Ok(())
    })
    .await
}
