//! Stores the parsed statements of the input.
use super::{
    Env,
    batch::{Batch, BoxedError},
    emit::QuadRow,
    key::{Key, Order},
    relation::Relation,
    run::KeySession,
    service::{Handle, Shared},
    tiers::Tiers,
};
use crate::engine::{
    datatypes::Mentions,
    id::{Id, TermClass},
};
use sort_governor::ColumnSession;
use std::{collections::HashMap, io, sync::Arc, time::Duration};
use tokio::sync::mpsc;

/// The statements of the input.
#[derive(Default)]
pub(super) struct Loaded {
    /// The default graph, until it is reasoned over.
    pub default: Relation,
    pub default_mentions: Mentions,
    /// All named graphs together.
    pub quads: Tiers<QuadRow, 4>,
    pub mentioned: Mentions,
    /// The IRIs of datatypes that the input uses as terms.
    // bounded: one for each datatype of the finite catalogue.
    pub datatypes: HashMap<Id, Mentions>,
}
impl Loaded {
    fn others(&self, env: &Arc<Env>) -> ColumnSession<QuadRow, 4, Env> {
        let runs = self.quads.runs().iter();
        runs.fold(env.sort(), |session, run| session.without(run.clone()))
    }
}

/// Statements on their way to the runs.
struct Loading<'a> {
    shared: &'a Shared,
    loaded: &'a mut Loaded,
    triples: KeySession,
    quads: ColumnSession<QuadRow, 4, Env>,
    /// Rows that are not in a run.
    waiting: u64,
    /// Rows to collect before the next run. It grows, so that the first output comes
    /// early and large inputs make few runs.
    limit: u64,
    /// Batches whose terms are looked up together.
    // bounded: `Budget::group_bytes`, or one batch.
    group: Vec<Arc<Batch>>,
    group_bytes: usize,
    group_terms: usize,
}
impl<'a> Loading<'a> {
    const FIRST: u64 = 16 * 1024;
    const LARGEST: u64 = 64 * 1024 * 1024;

    fn new(shared: &'a Shared, loaded: &'a mut Loaded) -> Self {
        Self {
            triples: loaded.default.others(shared.env.sort()),
            quads: loaded.others(&shared.env),
            shared,
            loaded,
            waiting: 0,
            limit: Self::FIRST,
            group: Vec::new(),
            group_bytes: 0,
            group_terms: 0,
        }
    }
    async fn add(&mut self, batch: Batch) -> io::Result<()> {
        self.group_bytes += batch.bytes();
        self.group_terms += batch.len();
        self.group.push(batch.seal());
        // With terms on disk, many batches share one pass over the known terms.
        let full = self.shared.lexicon.group_terms().is_none_or(|terms| {
            self.group_terms >= terms || self.group_bytes >= self.shared.env.budget.group_bytes()
        });
        if full {
            self.collect().await?;
        }
        if self.waiting >= self.limit {
            self.limit = (2 * self.limit).min(Self::LARGEST);
            self.store().await?;
        }
        Ok(())
    }
    /// Find the terms of the waiting batches, and sort their rows.
    async fn collect(&mut self) -> io::Result<()> {
        let group = std::mem::take(&mut self.group);
        (self.group_bytes, self.group_terms) = (0, 0);
        let resolved = self.shared.lexicon.resolve(&group).await?;
        for (batch, ids) in group.into_iter().zip(resolved) {
            self.mention(&batch, &ids);
            self.shared.count_unused(&batch, &ids).await?;
            // bounded: the rows of one batch.
            let (mut triples, mut quads) = (Vec::new(), Vec::new());
            for row in &batch.rows {
                let triple = row.triple.map(|index| ids[index as usize]);
                match row.graph {
                    None => triples.push(Key::new(Order::Pos, triple)),
                    Some(graph) => {
                        let [s, p, o] = triple;
                        quads.push([ids[graph as usize], p, o, s].map(Id::number));
                    }
                }
            }
            self.waiting += batch.rows.len() as u64;
            self.triples.extend(&triples).await?;
            self.quads.extend(&quads).await?;
        }
        Ok(())
    }
    fn mention(&mut self, batch: &Batch, ids: &[Id]) {
        let loaded = &mut *self.loaded;
        for rows in batch
            .rows
            .chunk_by(|a, b| a.graph.is_some() == b.graph.is_some())
        {
            let mentions = batch.mentions(rows);
            loaded.mentioned = loaded.mentioned.with(mentions);
            if rows[0].graph.is_none() {
                loaded.default_mentions = loaded.default_mentions.with(mentions);
            }
        }
        for (index, id) in ids.iter().enumerate() {
            let mentions = batch.mentioned(index as u32);
            if id.class() == TermClass::Iri && mentions != Mentions::default() {
                loaded.datatypes.insert(*id, mentions);
            }
        }
    }
    /// Make runs of the rows so far, and write the new ones.
    async fn store(&mut self) -> io::Result<()> {
        let env = &self.shared.env;
        self.waiting = 0;
        let triples = std::mem::replace(&mut self.triples, env.sort());
        let quads = std::mem::replace(&mut self.quads, env.sort());
        let (triples, quads) = (triples.finish().await?, quads.finish().await?);
        self.shared.emit_asserted(&triples).await?;
        self.shared.emit_asserted(&quads).await?;
        self.loaded.default.push(env, triples).await?;
        self.loaded.quads.push(env, quads).await?;
        self.triples = self.loaded.default.others(env.sort());
        self.quads = self.loaded.others(env);
        Ok(())
    }
    async fn finish(&mut self) -> io::Result<()> {
        self.collect().await?;
        self.store().await
    }
}

/// Why the input is not stored.
#[derive(Debug)]
pub(crate) enum LoadError {
    /// The source of the statements failed. Those before it are stored.
    Source(BoxedError),
    Storage(io::Error),
}
impl From<io::Error> for LoadError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}

impl Handle {
    /// Store parsed statements in the order in which they arrive.
    pub async fn load(
        &self,
        mut batches: mpsc::Receiver<tokio::task::JoinHandle<Batch>>,
    ) -> Result<(), LoadError> {
        /// How long rows wait for more input before they are written.
        const PATIENCE: Duration = Duration::from_millis(20);
        let mut loaded = self.0.loaded.lock().await;
        let mut loading = Loading::new(&self.0, &mut loaded);
        loop {
            let next = async {
                match batches.recv().await {
                    Some(batch) => batch.await.map(Some).map_err(io::Error::other),
                    None => Ok(None),
                }
            };
            let mut next = std::pin::pin!(next);
            let batch = if loading.waiting == 0 && loading.group.is_empty() {
                next.await?
            } else {
                tokio::select! {
                    batch = &mut next => batch?,
                    () = tokio::time::sleep(PATIENCE) => {
                        loading.finish().await?;
                        next.await?
                    }
                }
            };
            let Some(mut batch) = batch else { break };
            let failure = batch.failure.take();
            loading.add(batch).await?;
            if let Some(error) = failure {
                loading.finish().await?;
                return Err(LoadError::Source(error));
            }
        }
        Ok(loading.finish().await?)
    }
    /// The datatypes that all graphs together mention.
    pub async fn mentions(&self) -> Mentions {
        self.0.loaded.lock().await.mentioned
    }
}
