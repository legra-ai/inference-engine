//! One graph of the scratch store, as the reasoner reads and extends it.
use super::{
    id::{GraphId, Id},
    store::{AsView, Derivation, EncodedTerm, Handle, Pass, PatternCursor, SchemaFirst, View},
    work::Work,
};
use crate::reasoning::{
    Inference, ReasoningStore, RoundStep, RuleRound, TripleCursor, TripleSource,
};
use std::{
    collections::HashMap,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    io,
    sync::Arc,
};

/// Vocabulary identifiers kept in memory.
const KNOWN_IRIS: usize = 1024;

pub(super) struct Store {
    pub storage: Handle,
    pub graph: GraphId,
    pub work: Arc<Work>,
    stored: StoredTriples,
    // bounded: KNOWN_IRIS vocabulary terms.
    iris: HashMap<String, Id>,
    /// New triples not yet reported to the reasoner.
    novel: u64,
    /// The round that the store evaluates itself.
    derivation: Option<Derivation>,
    /// The passes of a round that closes the schema first.
    passes: Option<SchemaFirst>,
    /// What these passes left for the next round: a fixpoint, or nothing.
    closed: Option<Option<View>>,
    matches: u64,
}
impl Store {
    pub fn new(storage: Handle, graph: GraphId, work: Arc<Work>) -> Self {
        Self {
            storage,
            graph,
            work,
            stored: StoredTriples::new(),
            iris: HashMap::new(),
            novel: 0,
            derivation: None,
            passes: None,
            closed: None,
            matches: 0,
        }
    }
    /// Start the next pass, or end them.
    async fn next_pass(&mut self) -> io::Result<()> {
        let Some(mut passes) = self.passes.take() else {
            return Ok(());
        };
        let (view, novel) = self.storage.view(self.graph).await?;
        self.novel += novel;
        match passes.next(&self.storage, view.clone()).await? {
            Pass::Rules(rules, earlier) => {
                let storage = &self.storage;
                let derivation = storage.derive_with(&passes, &rules, &view, earlier.as_ref());
                self.derivation = Some(derivation);
                self.passes = Some(passes);
            }
            Pass::Closed(view) => self.closed = Some(Some(view)),
            Pass::Incomplete => {
                if std::env::var_os("IE_EXPERIMENT_STATS").is_some() {
                    eprintln!("store: the general evaluator takes over");
                }
                self.closed = Some(None);
            }
        }
        Ok(())
    }
}

/// Some triples that the graph is known to hold.
///
/// Rules derive the same fact many times, often in a row. Triples are never
/// removed, so remembering a stored one is always right, and forgetting one only
/// costs a lookup.
struct StoredTriples {
    // bounded: SLOTS triples; a new one replaces the one in its slot.
    slots: Box<[Option<[Id; 3]>]>,
    hasher: BuildHasherDefault<DefaultHasher>,
}
impl StoredTriples {
    const SLOTS: usize = 1 << 18;
    fn new() -> Self {
        Self {
            slots: vec![None; Self::SLOTS].into_boxed_slice(),
            hasher: BuildHasherDefault::default(),
        }
    }
    fn slot(&self, triple: &[Id; 3]) -> usize {
        self.hasher.hash_one(triple) as usize % Self::SLOTS
    }
    fn contains(&self, triple: &[Id; 3]) -> bool {
        self.slots[self.slot(triple)] == Some(*triple)
    }
    fn add(&mut self, triple: [Id; 3]) {
        let slot = self.slot(&triple);
        self.slots[slot] = Some(triple);
    }
}

/// The rows that a graph had when the snapshot was taken.
pub(super) struct Snapshot {
    storage: Handle,
    view: View,
    work: Arc<Work>,
}
impl Snapshot {
    fn cursor(&self, view: PatternCursor) -> io::Result<Cursor> {
        self.work.step()?;
        Ok(Cursor {
            source: view,
            rows: Vec::new(),
            next: 0,
            work: self.work.clone(),
        })
    }
}
impl AsView for Snapshot {
    fn as_view(&self) -> &View {
        &self.view
    }
}
pub(super) struct Cursor {
    source: PatternCursor,
    // bounded: the rows of one block.
    rows: Vec<[Id; 3]>,
    next: usize,
    work: Arc<Work>,
}
impl ReasoningStore for Store {
    type Term = Id;
    type Error = io::Error;
    type Snapshot = Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<Id> {
        if let Some(id) = self.iris.get(iri) {
            return Ok(*id);
        }
        self.work.step()?;
        let node = oxrdf::NamedNode::new(iri).map_err(io::Error::other)?;
        let term = EncodedTerm::new(&node.into(), usize::MAX)?;
        let id = self.storage.resolve(term).await?;
        if self.iris.len() < KNOWN_IRIS {
            self.iris.insert(iri.to_owned(), id);
        }
        Ok(id)
    }
    async fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.work.step()?;
        let (view, novel) = self.storage.view(self.graph).await?;
        self.novel += novel;
        Ok(Snapshot {
            storage: self.storage.clone(),
            view,
            work: self.work.clone(),
        })
    }
    async fn contains(&mut self, triple: &[Id; 3]) -> io::Result<bool> {
        if self.stored.contains(triple) {
            return Ok(true);
        }
        self.work.step()?;
        let stored = self.storage.contains(self.graph, *triple).await?;
        if stored {
            self.stored.add(*triple);
        }
        Ok(stored)
    }
    // The scratch store is private and removed at the end, and the command has no
    // way to ask for an explanation, so it does not keep the evidence.
    async fn insert_inferred(&mut self, inference: Inference<Id>) -> io::Result<bool> {
        if self.stored.contains(&inference.triple) {
            return Ok(false);
        }
        self.work.step()?;
        let novel = self.storage.insert(self.graph, inference.triple).await?;
        self.stored.add(inference.triple);
        Ok(novel)
    }
    async fn stage(&mut self, inference: Inference<Id>) -> io::Result<u64> {
        if !self.stored.contains(&inference.triple) {
            self.work.step()?;
            self.novel += self.storage.offer(self.graph, inference.triple).await?;
            self.stored.add(inference.triple);
        }
        Ok(std::mem::take(&mut self.novel))
    }
    async fn settle(&mut self) -> io::Result<u64> {
        self.novel += self.storage.settle(self.graph).await?;
        Ok(std::mem::take(&mut self.novel))
    }
    async fn begin_round(&mut self, round: RuleRound<'_, Snapshot>) -> io::Result<bool> {
        self.matches = 0;
        if round.earlier.is_none() && self.storage.closes_schema_first() {
            self.passes = SchemaFirst::new(&round);
            if self.passes.is_some() {
                self.next_pass().await?;
                return Ok(true);
            }
        }
        let earlier = round.earlier.map(AsView::as_view);
        let closed = self.closed.take();
        let earlier = closed.as_ref().map_or(earlier, Option::as_ref);
        self.derivation = Some(self.storage.derive(&round, earlier));
        Ok(true)
    }
    async fn next_step(&mut self) -> io::Result<RoundStep<Id>> {
        while let Some(derivation) = self.derivation.as_mut() {
            match self.storage.advance(self.graph, derivation).await? {
                Ok(inference) => return Ok(RoundStep::Review(inference)),
                Err([novel, matches]) => {
                    self.derivation = None;
                    self.work.steps(matches)?;
                    self.novel += novel;
                    self.matches += matches;
                    self.next_pass().await?;
                    if self.derivation.is_none() {
                        let matches = self.matches;
                        return Ok(RoundStep::Done { matches });
                    }
                }
            }
        }
        Err(io::Error::other("no round is active"))
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}
impl TripleSource for Snapshot {
    type Term = Id;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, pattern: [Option<Id>; 3]) -> io::Result<Cursor> {
        self.cursor(self.storage.scan(self.view.runs(), pattern))
    }
    async fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<Id>; 3],
    ) -> io::Result<Option<Cursor>> {
        let added = self.view.added(&earlier.view);
        self.cursor(self.storage.scan(added, pattern)).map(Some)
    }
}
impl TripleCursor for Cursor {
    type Term = Id;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[Id; 3]>> {
        self.work.step()?;
        while self.next == self.rows.len() {
            self.next = 0;
            if !self.source.next(&mut self.rows).await? {
                return Ok(None);
            }
        }
        self.next += 1;
        Ok(Some(self.rows[self.next - 1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{args::Args, store::Service};
    use crate::reasoning::{ExecutionProfile, Reasoner, RunLimits};
    use clap::Parser;
    use std::num::{NonZeroU32, NonZeroU64};

    const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

    struct Fixture {
        _output: tempfile::TempDir,
        service: Service,
        store: Store,
    }
    impl Fixture {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let output = directory.path().join("out.nq");
            let args = Args::parse_from(["inference-engine", "-o", output.to_str().unwrap()]);
            let (service, storage) = Service::start(&args).unwrap();
            Self {
                _output: directory,
                service,
                store: Store::new(storage, GraphId::DEFAULT, Arc::new(Work::new(100_000))),
            }
        }
        async fn assert(&self, triple: [&str; 3], graph: Option<&str>) {
            let encode = |iri: &str| {
                let node = oxrdf::NamedNode::new(iri).unwrap();
                EncodedTerm::new(&node.into(), 1024).unwrap()
            };
            let mut batch = self.store.storage.batch();
            let triple = triple.map(|iri| batch.encoded(&encode(iri)).unwrap());
            let graph = graph.map(|iri| batch.encoded(&encode(iri)).unwrap());
            batch.state(triple, graph);
            let (sender, batches) = tokio::sync::mpsc::channel(1);
            sender.send(tokio::spawn(async { batch })).await.unwrap();
            drop(sender);
            self.store.storage.load(batches).await.unwrap();
        }
        fn finish(self) {
            let Self { service, store, .. } = self;
            drop(store);
            service.join().unwrap();
        }
    }
    async fn count(source: &Snapshot, pattern: [Option<Id>; 3]) -> usize {
        let mut rows = source.scan(pattern).await.unwrap();
        let mut count = 0;
        while let Some(row) = rows.next().await.unwrap() {
            assert!((0..3).all(|i| pattern[i].is_none_or(|term| row[i] == term)));
            count += 1;
        }
        count
    }

    #[tokio::test]
    async fn every_probe_shape_is_exact_and_graph_scoped() {
        let mut fixture = Fixture::new();
        let rows = [
            ["urn:a", "urn:p", "urn:b"],
            ["urn:a", "urn:q", "urn:c"],
            ["urn:c", "urn:p", "urn:b"],
        ];
        for row in rows {
            fixture.assert(row, None).await;
        }
        fixture.assert(rows[0], Some("urn:a")).await;
        let mut ids = [[Id::MIN; 3]; 3];
        for (ids, row) in ids.iter_mut().zip(rows) {
            for (id, iri) in ids.iter_mut().zip(row) {
                *id = fixture.store.resolve_iri(iri).await.unwrap();
            }
        }
        let snapshot = fixture.store.snapshot().await.unwrap();
        for mask in 0..8 {
            let pattern = std::array::from_fn(|i| (mask & (1 << i) != 0).then_some(ids[0][i]));
            let expected = ids
                .iter()
                .filter(|r| (0..3).all(|i| pattern[i].is_none_or(|v| r[i] == v)))
                .count();
            assert_eq!(count(&snapshot, pattern).await, expected, "probe {mask}");
        }
        drop(snapshot);
        fixture.finish();
    }

    // More rows than one demand, so every scan crosses several of them.
    #[tokio::test]
    async fn snapshots_stay_frozen_while_a_run_adds_rows() {
        const DOGS: usize = 5000;
        let mut fixture = Fixture::new();
        fixture
            .assert(["urn:Dog", SUBCLASS, "urn:Animal"], None)
            .await;
        for i in 0..DOGS {
            fixture
                .assert([&format!("urn:dog:{i}"), TYPE, "urn:Dog"], None)
                .await;
        }
        let animal = fixture.store.resolve_iri("urn:Animal").await.unwrap();
        let dog = fixture.store.resolve_iri("urn:Dog").await.unwrap();
        let ty = fixture.store.resolve_iri(TYPE).await.unwrap();
        let of = |class| [None, Some(ty), Some(class)];
        let old = fixture.store.snapshot().await.unwrap();
        // Open and partly read before the run, finished after it.
        let mut open = old.scan([None, Some(ty), None]).await.unwrap();
        for _ in 0..10 {
            open.next().await.unwrap().unwrap();
        }
        let limits = RunLimits::new(
            NonZeroU32::new(10).unwrap(),
            NonZeroU64::new(10_000).unwrap(),
            NonZeroU64::new(100_000).unwrap(),
        );
        let report = Reasoner::new(ExecutionProfile::RdfsSubclass, limits)
            .run(&mut fixture.store)
            .await
            .unwrap();
        assert_eq!(report.inferred, DOGS as u64);
        let mut rest = 0;
        while let Some([_, _, class]) = open.next().await.unwrap() {
            assert_eq!(class, dog);
            rest += 1;
        }
        assert_eq!(rest, DOGS - 10);
        assert_eq!(count(&old, of(animal)).await, 0);
        assert_eq!(count(&old, of(dog)).await, DOGS);
        let new = fixture.store.snapshot().await.unwrap();
        assert_eq!(count(&new, of(animal)).await, DOGS);
        drop((old, new, open));
        fixture.finish();
    }

    #[tokio::test]
    async fn a_missing_scratch_directory_is_an_error() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing");
        let args = Args::parse_from([
            "inference-engine",
            "--scratch-dir",
            missing.to_str().unwrap(),
        ]);
        let error = Service::start(&args).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
