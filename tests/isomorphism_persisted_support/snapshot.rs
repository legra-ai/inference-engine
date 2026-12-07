//! Immutable native graph/catalog cursors with distinct typed key domains.
use super::disk::{Db, Key, Left, NAMES, NESTED, ROWS, Right, TERMS};
use inference_engine::{
    entailment::EntailmentTerms,
    graph_analysis::{
        DatasetSnapshot, GraphNameCursor,
        isomorphism::{IdentityBridge, IdentityComparison, IdentityModel},
    },
    reasoning::{TripleCursor, TripleSource},
};
use redb::{ReadableDatabase, ReadableTable};
use std::{
    fmt, io,
    marker::PhantomData,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug)]
pub enum Fault {
    None,
    IoAtEof(u64),
    CancelAtEof(u64),
}
#[derive(Clone)]
pub struct Snapshot<K> {
    pub db: Db,
    pub cancelled: Arc<AtomicBool>,
    pub rows_read: Arc<AtomicU64>,
    eof_reads: Arc<AtomicU64>,
    fault: Fault,
    key: PhantomData<K>,
}
impl<K: Key> Snapshot<K> {
    pub fn new(db: Db, fault: Fault) -> Self {
        Self {
            db,
            cancelled: Arc::new(AtomicBool::new(false)),
            rows_read: Arc::new(AtomicU64::new(0)),
            eof_reads: Arc::new(AtomicU64::new(0)),
            fault,
            key: PhantomData,
        }
    }
    fn eof(&self) -> io::Result<()> {
        let n = self.eof_reads.fetch_add(1, Ordering::SeqCst) + 1;
        match self.fault {
            Fault::IoAtEof(at) if at == n => {
                Err(io::Error::other("injected late native cursor I/O"))
            }
            Fault::CancelAtEof(at) if at == n => {
                self.cancelled.store(true, Ordering::SeqCst);
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
#[derive(PartialEq, Eq)]
enum Fixed {
    Iri(iri_rfc3987::Iri<String>),
    Literal(rdf_structural_model::Literal),
}
fn checked(kind: u8, lexical: &str) -> io::Result<Fixed> {
    match kind {
        0 => Ok(Fixed::Iri(
            iri_rfc3987::Iri::parse(lexical)
                .map_err(io::Error::other)?
                .into(),
        )),
        3 => Ok(Fixed::Literal(
            serde_json::from_str(lexical).map_err(io::Error::other)?,
        )),
        _ => Err(io::Error::other("unsupported fixed identity")),
    }
}
impl<K: Key> EntailmentTerms for Snapshot<K> {
    type Term = K;
    type Error = io::Error;
    async fn is_blank(&self, key: &K) -> io::Result<bool> {
        let key = key.raw();
        self.db
            .read(move |db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let table = tx.open_table(TERMS).map_err(io::Error::other)?;
                let value = table
                    .get(key)
                    .map_err(io::Error::other)?
                    .ok_or_else(|| io::Error::other("unknown native key"))?;
                Ok(value.value().0 == 1)
            })
            .await
    }
    async fn triple_term(&self, key: &K) -> io::Result<Option<[K; 3]>> {
        let key = key.raw();
        self.db
            .read(move |db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let table = tx.open_table(NESTED).map_err(io::Error::other)?;
                let value = table.get(key).map_err(io::Error::other)?;
                value
                    .map(|v| {
                        let (a, b, c) = v.value();
                        Ok([K::from_raw(a)?, K::from_raw(b)?, K::from_raw(c)?])
                    })
                    .transpose()
            })
            .await
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}
pub struct Graph<K: Key> {
    snapshot: Snapshot<K>,
    graph: u64,
}
pub struct Rows<K: Key> {
    snapshot: Snapshot<K>,
    graph: u64,
    next: u64,
    pattern: [Option<K>; 3],
}
impl<K: Key> TripleSource for Graph<K> {
    type Term = K;
    type Error = io::Error;
    type Cursor = Rows<K>;
    async fn scan(&self, pattern: [Option<K>; 3]) -> io::Result<Rows<K>> {
        Ok(Rows {
            snapshot: self.snapshot.clone(),
            graph: self.graph,
            next: 0,
            pattern,
        })
    }
}
impl<K: Key> TripleCursor for Rows<K> {
    type Term = K;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[K; 3]>> {
        let graph = self.graph;
        let next = self.next;
        let pattern = self.pattern;
        let found = self
            .snapshot
            .db
            .read(move |db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let table = tx.open_table(ROWS).map_err(io::Error::other)?;
                for entry in table
                    .range((graph, next)..=(graph, u64::MAX))
                    .map_err(io::Error::other)?
                {
                    let (key, value) = entry.map_err(io::Error::other)?;
                    let (a, b, c) = value.value();
                    let row = [K::from_raw(a)?, K::from_raw(b)?, K::from_raw(c)?];
                    if pattern
                        .iter()
                        .zip(&row)
                        .all(|(wanted, actual)| wanted.is_none_or(|w| w == *actual))
                    {
                        return Ok(Some((key.value().1, row)));
                    }
                }
                Ok(None)
            })
            .await?;
        match found {
            Some((ordinal, row)) => {
                self.next = ordinal
                    .checked_add(1)
                    .ok_or_else(|| io::Error::other("ordinal overflow"))?;
                self.snapshot.rows_read.fetch_add(1, Ordering::SeqCst);
                Ok(Some(row))
            }
            None => {
                self.snapshot.eof()?;
                Ok(None)
            }
        }
    }
}
pub struct Names<K: Key> {
    snapshot: Snapshot<K>,
    next: u64,
}
impl<K: Key> GraphNameCursor for Names<K> {
    type Name = K;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<K>> {
        let next = self.next;
        let value = self
            .snapshot
            .db
            .read(move |db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let table = tx.open_table(NAMES).map_err(io::Error::other)?;
                table
                    .range(next..)
                    .map_err(io::Error::other)?
                    .next()
                    .map(|entry| entry.map(|(k, _)| k.value()).map_err(io::Error::other))
                    .transpose()
            })
            .await?;
        match value {
            Some(raw) => {
                self.next = raw
                    .checked_add(1)
                    .ok_or_else(|| io::Error::other("name overflow"))?;
                Ok(Some(K::from_raw(raw)?))
            }
            None => {
                self.snapshot.eof()?;
                Ok(None)
            }
        }
    }
}
impl<K: Key> DatasetSnapshot for Snapshot<K> {
    type GraphName = K;
    type Graph = Graph<K>;
    type Names = Names<K>;
    async fn named_graphs(&self) -> io::Result<Names<K>> {
        Ok(Names {
            snapshot: self.clone(),
            next: 0,
        })
    }
    async fn default_graph(&self) -> io::Result<Graph<K>> {
        Ok(Graph {
            snapshot: self.clone(),
            graph: 0,
        })
    }
    async fn named_graph(&self, name: &K) -> io::Result<Option<Graph<K>>> {
        let raw = name.raw();
        let exists = self
            .db
            .read(move |db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let table = tx.open_table(NAMES).map_err(io::Error::other)?;
                Ok(table.get(raw).map_err(io::Error::other)?.is_some())
            })
            .await?;
        Ok(exists.then(|| Graph {
            snapshot: self.clone(),
            graph: raw,
        }))
    }
}
#[derive(Debug)]
pub enum IdentityError {
    Io(io::Error),
    ByteLimit,
}
impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "identity I/O: {e}"),
            Self::ByteLimit => f.write_str("identity byte budget"),
        }
    }
}
impl std::error::Error for IdentityError {}
pub struct Bridge {
    pub left: Db,
    pub right: Db,
}
impl IdentityBridge<Snapshot<Left>, Snapshot<Right>> for Bridge {
    type Error = IdentityError;
    async fn source_name_term(&self, name: &Left) -> Result<Left, IdentityError> {
        Ok(*name)
    }
    async fn target_name_term(&self, name: &Right) -> Result<Right, IdentityError> {
        Ok(*name)
    }
    async fn same_fixed_atomic(
        &self,
        _model: IdentityModel,
        left: &Left,
        right: &Right,
        remaining: u64,
    ) -> Result<IdentityComparison, IdentityError> {
        let left = left.raw();
        let right = right.raw();
        let right_db = self.right.0.clone();
        self.left
            .read(move |left_db| {
                let ltx = left_db.begin_read().map_err(io::Error::other)?;
                let rtx = right_db.begin_read().map_err(io::Error::other)?;
                let lt = ltx.open_table(TERMS).map_err(io::Error::other)?;
                let rt = rtx.open_table(TERMS).map_err(io::Error::other)?;
                let lv = lt
                    .get(left)
                    .map_err(io::Error::other)?
                    .ok_or_else(|| io::Error::other("missing source atomic"))?;
                let rv = rt
                    .get(right)
                    .map_err(io::Error::other)?
                    .ok_or_else(|| io::Error::other("missing target atomic"))?;
                let (lk, ls) = lv.value();
                let (rk, rs) = rv.value();
                // Charge each kind byte plus every UTF8 native identity-payload byte,
                // including retained source spelling/JSON framing. Storage page/cache
                // bytes are not identity bytes. Refuse BEFORE payload decoding.
                let bytes = u64::try_from(ls.len() + rs.len() + 2).map_err(io::Error::other)?;
                if bytes > remaining {
                    return Ok(Err(IdentityError::ByteLimit));
                }
                if ls.len() > 512 || rs.len() > 512 {
                    return Err(io::Error::other("fixture atomic cap"));
                }
                let l = checked(lk, ls)?;
                let r = checked(rk, rs)?;
                // Both complete native variable-length values are inspected, even
                // when their fixed RDF identities differ; no prefix-only success.
                Ok(Ok(IdentityComparison {
                    equal: l == r,
                    bytes,
                }))
            })
            .await
            .map_err(IdentityError::Io)?
    }
}
