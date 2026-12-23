//! What the reasoner sees of the stored rows.
mod intersections;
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
