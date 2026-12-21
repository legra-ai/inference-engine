//! One graph of the scratch store, as the reasoner reads and extends it.
use super::{
    id::{Id, TermClass},
    store::{AsView, Base, Derivation, Graph, Handle, PatternCursor, Typing, View},
    work::Work,
};
use crate::reasoning::{
    Inference, LiteralTyping, ReasoningStore, Roots, RoundStep, RuleRound, TripleCursor,
    TripleSource,
};
use std::{
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    io,
    sync::Arc,
};

pub(super) struct Store {
    pub storage: Handle,
    pub graph: Graph,
    pub work: Arc<Work>,
    stored: StoredTriples,
    /// New triples not yet reported to the reasoner.
    novel: u64,
    /// The round that the store evaluates itself.
    derivation: Option<Derivation>,
}
impl Store {
    pub fn new(storage: Handle, graph: Graph, work: Arc<Work>) -> Self {
        Self {
            storage,
            graph,
            work,
            stored: StoredTriples::new(),
            novel: 0,
            derivation: None,
        }
    }
    fn at(&self, view: View) -> Snapshot {
        Snapshot {
            storage: self.storage.clone(),
            view,
            work: self.work.clone(),
        }
    }
    /// Add the rows of the closed empty graph. The result has only those.
    pub async fn start_from(&mut self, base: &Base) -> io::Result<Snapshot> {
        // Rows that were reported as new must be stored before the base has them.
        self.novel += self.graph.settle().await?;
        let view = self.graph.start_from(base).await?;
        Ok(self.at(view))
    }
}

/// Some triples that the graph is known to hold.
///
/// Rules derive the same fact many times, often in a row. Triples are never
/// removed, so remembering a stored one is always right, and forgetting one only
/// costs a lookup.
struct StoredTriples {
    // bounded: MOST triples; a new one replaces the one in its slot.
    slots: Box<[Option<[Id; 3]>]>,
    /// Triples added since the table has this size.
    added: usize,
    hasher: BuildHasherDefault<DefaultHasher>,
}
impl StoredTriples {
    /// Most graphs of a large collection are small.
    const FIRST: usize = 1 << 8;
    const MOST: usize = 1 << 18;
    fn new() -> Self {
        Self {
            slots: vec![None; Self::FIRST].into(),
            added: 0,
            hasher: BuildHasherDefault::default(),
        }
    }
    fn slot(&self, triple: &[Id; 3]) -> usize {
        self.hasher.hash_one(triple) as usize % self.slots.len()
    }
    fn contains(&self, triple: &[Id; 3]) -> bool {
        self.slots[self.slot(triple)] == Some(*triple)
    }
    fn add(&mut self, triple: [Id; 3]) {
        if self.added == self.slots.len() && self.added < Self::MOST {
            self.grow();
        }
        self.added += 1;
        let slot = self.slot(&triple);
        self.slots[slot] = Some(triple);
    }
    fn grow(&mut self) {
        let larger = vec![None; 4 * self.slots.len()].into();
        let smaller = std::mem::replace(&mut self.slots, larger);
        self.added = 0;
        for triple in smaller.into_iter().flatten() {
            self.add(triple);
        }
    }
}

/// The rows that a graph had when the snapshot was taken.
pub(super) struct Snapshot {
    storage: Handle,
    view: View,
    work: Arc<Work>,
}
impl Snapshot {
    fn cursor(&self, source: PatternCursor, roots: Option<Roots>) -> io::Result<Cursor> {
        self.work.step()?;
        Ok(Cursor {
            source: Some(source),
            roots,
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
    source: Option<PatternCursor>,
    /// Which rows to pass on, if not all.
    roots: Option<Roots>,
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
        self.work.step()?;
        self.storage.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.work.step()?;
        let (view, novel) = self.graph.view().await?;
        self.novel += novel;
        Ok(self.at(view))
    }
    async fn contains(&mut self, triple: &[Id; 3]) -> io::Result<bool> {
        if self.stored.contains(triple) {
            return Ok(true);
        }
        self.work.step()?;
        let stored = self.graph.contains(*triple).await?;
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
        let (new, others) = self.graph.insert(inference.triple).await?;
        self.novel += others;
        self.stored.add(inference.triple);
        Ok(new)
    }
    async fn stage(&mut self, inference: Inference<Id>) -> io::Result<u64> {
        if !self.stored.contains(&inference.triple) {
            self.work.step()?;
            self.novel += self.graph.offer(inference.triple).await?;
            self.stored.add(inference.triple);
        }
        Ok(std::mem::take(&mut self.novel))
    }
    async fn settle(&mut self) -> io::Result<u64> {
        self.novel += self.graph.settle().await?;
        Ok(std::mem::take(&mut self.novel))
    }
    async fn begin_round(&mut self, round: RuleRound<'_, Snapshot>) -> io::Result<bool> {
        self.derivation = Some(self.graph.derive(&round));
        Ok(true)
    }
    async fn next_step(&mut self) -> io::Result<RoundStep<Id>> {
        let derivation = self.derivation.as_mut();
        let derivation = derivation.ok_or_else(|| io::Error::other("no round is active"))?;
        match self.graph.advance(derivation).await? {
            Ok(inference) => Ok(RoundStep::Review(inference)),
            Err([novel, matches]) => {
                self.derivation = None;
                self.work.steps(matches)?;
                self.novel += novel;
                Ok(RoundStep::Done { matches })
            }
        }
    }
    async fn type_literals(
        &mut self,
        typing: LiteralTyping<'_, Snapshot>,
    ) -> io::Result<Option<u64>> {
        self.work.step()?;
        let wanted = Typing {
            rdf_type: typing.rdf_type,
            classes: typing.classes,
            tolerant: typing.tolerant,
        };
        self.novel += self.graph.settle().await?;
        self.graph.type_literals(&typing.source.view, wanted).await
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
        self.cursor(self.view.scan(&self.storage, pattern), None)
    }
    async fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<Id>; 3],
    ) -> io::Result<Option<Cursor>> {
        let added = self.view.scan_added(&self.storage, &earlier.view, pattern);
        self.cursor(added, None).map(Some)
    }
    async fn scan_roots(&self, roots: Roots) -> io::Result<Option<Cursor>> {
        let all = self.view.scan(&self.storage, [None; 3]);
        let mut rows = self.cursor(all, Some(roots))?;
        if !self.storage.may_have(roots) {
            rows.source = None;
        }
        Ok(Some(rows))
    }
}
impl Roots {
    /// Whether a phase needs a row with this term. The terms in a triple term are not
    /// looked at.
    pub(super) fn include(self, term: Id) -> bool {
        match term.class() {
            TermClass::Triple => true,
            TermClass::ContainerIri => self == Self::ContainerProperties,
            TermClass::UncertainLiteral(_) => self == Self::UncertainLiterals,
            _ => false,
        }
    }
}
impl TripleCursor for Cursor {
    type Term = Id;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[Id; 3]>> {
        self.work.step()?;
        while self.next == self.rows.len() {
            self.next = 0;
            let Some(source) = &mut self.source else {
                return Ok(None);
            };
            if !source.next(&mut self.rows).await? {
                self.source = None;
                self.rows.clear();
            }
            if let Some(roots) = self.roots {
                let needed = |row: &[Id; 3]| row.iter().any(|term| roots.include(*term));
                self.rows.retain(needed);
            }
        }
        self.next += 1;
        Ok(Some(self.rows[self.next - 1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{
        args::Args,
        id::GraphId,
        store::{EncodedTerm, Service},
    };
    use crate::reasoning::{ExecutionProfile, Reasoner, RunLimits};
    use clap::Parser;
    use std::num::{NonZeroU32, NonZeroU64};

    const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

    struct Fixture {
        _output: tempfile::TempDir,
        service: Service,
        storage: Handle,
    }
    impl Fixture {
        fn new(options: &[&str]) -> Self {
            let directory = tempfile::tempdir().unwrap();
            let output = directory.path().join("out.nq");
            let command = ["inference-engine", "-o", output.to_str().unwrap()];
            let args = Args::parse_from(command.iter().chain(options));
            let (service, storage) = Service::start(&args).unwrap();
            Self {
                _output: directory,
                service,
                storage,
            }
        }
        async fn assert(&self, triple: [&str; 3], graph: Option<&str>) {
            let mut batch = self.storage.batch();
            let mut add = |iri: &str| batch.encoded(&EncodedTerm::iri(iri).unwrap()).unwrap();
            let triple = triple.map(&mut add);
            let graph = graph.map(add);
            batch.state(triple, graph);
            let (sender, batches) = tokio::sync::mpsc::channel(1);
            sender.send(tokio::spawn(async { batch })).await.unwrap();
            drop(sender);
            self.storage.load(batches).await.unwrap();
        }
        async fn store(&self, after: Option<GraphId>) -> Store {
            let graph = self.storage.next_graph(after).await.unwrap().unwrap();
            let work = Arc::new(Work::new(100_000));
            Store::new(self.storage.clone(), graph, work)
        }
        fn finish(self) {
            let Self {
                service, storage, ..
            } = self;
            drop(storage);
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
        let fixture = Fixture::new(&[]);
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
                *id = fixture.storage.resolve_iri(iri).await.unwrap();
            }
        }
        let (mut default, mut named) = (
            fixture.store(None).await,
            fixture.store(Some(GraphId::DEFAULT)).await,
        );
        let snapshots = [
            (default.snapshot().await.unwrap(), &ids[..]),
            (named.snapshot().await.unwrap(), &ids[..1]),
        ];
        for (snapshot, ids) in &snapshots {
            for mask in 0..8 {
                let pattern = std::array::from_fn(|i| (mask & (1 << i) != 0).then_some(ids[0][i]));
                let expected = ids
                    .iter()
                    .filter(|r| (0..3).all(|i| pattern[i].is_none_or(|v| r[i] == v)))
                    .count();
                assert_eq!(count(snapshot, pattern).await, expected, "probe {mask}");
            }
        }
        drop((snapshots, default, named));
        fixture.finish();
    }

    // More rows than one demand, so every scan crosses several of them.
    #[tokio::test]
    async fn snapshots_stay_frozen_while_a_run_adds_rows() {
        const DOGS: usize = 5000;
        let fixture = Fixture::new(&[]);
        fixture
            .assert(["urn:Dog", SUBCLASS, "urn:Animal"], None)
            .await;
        for i in 0..DOGS {
            fixture
                .assert([&format!("urn:dog:{i}"), TYPE, "urn:Dog"], None)
                .await;
        }
        let animal = fixture.storage.resolve_iri("urn:Animal").await.unwrap();
        let dog = fixture.storage.resolve_iri("urn:Dog").await.unwrap();
        let ty = fixture.storage.resolve_iri(TYPE).await.unwrap();
        let of = |class| [None, Some(ty), Some(class)];
        let mut store = fixture.store(None).await;
        let old = store.snapshot().await.unwrap();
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
            .run(&mut store)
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
        let new = store.snapshot().await.unwrap();
        assert_eq!(count(&new, of(animal)).await, DOGS);
        drop((old, new, open, store));
        fixture.finish();
    }

    #[tokio::test]
    async fn a_scratch_failure_reaches_the_next_operation() {
        // With next to no memory, all rows go to disk.
        let fixture = Fixture::new(&["--max-memory", "1"]);
        fixture.assert(["urn:a", "urn:p", "urn:b"], None).await;
        let mut store = fixture.store(None).await;
        let snapshot = store.snapshot().await.unwrap();
        assert_eq!(count(&snapshot, [None; 3]).await, 1);
        fixture.storage.lose_scratch();
        let mut rows = snapshot.scan([None; 3]).await.unwrap();
        let error = rows.next().await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        drop((rows, snapshot, store));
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
