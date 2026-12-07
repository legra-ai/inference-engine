//! Completed-closure probe faults cannot become intensional subclass decisions.
#[allow(dead_code)]
mod declaration_support;
#[allow(dead_code)]
mod schema_fault_support;
#[allow(dead_code)]
mod source_support;
use declaration_support::checker;
use inference_engine::{
    entailment::{EntailmentError, Rdfs12FragmentError, Rdfs12SchemaOutcome},
    reasoning::{Inference, ReasoningStore, TripleCursor, TripleSource},
};
use source_support::{Fixture, MemoryStore};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

fn fixture() -> (Fixture, [u64; 3]) {
    let mut f = Fixture::new();
    let x = f.iri("urn:subclass:fault:X");
    let y = f.iri("urn:subclass:fault:Y");
    let class = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
    f.store.inner.asserted.insert([x, 1, class]);
    (f, [x, 2, y])
}
#[derive(Clone, Copy)]
enum Fault {
    Open,
    Read,
    Eof,
    WrongRow,
    Cancel,
}
struct FaultState {
    goal: [u64; 3],
    fault: Fault,
    enabled: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    queries: AtomicUsize,
}
struct Graph<S> {
    inner: S,
    state: Arc<FaultState>,
}
struct Cursor<C> {
    inner: C,
    state: Arc<FaultState>,
    fault: Option<Fault>,
}
impl<S: TripleSource<Term = u64, Error = io::Error>> TripleSource for Graph<S> {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Self::Cursor> {
        let active =
            self.state.enabled.load(Ordering::Relaxed) && pattern == self.state.goal.map(Some);
        if active {
            self.state.queries.fetch_add(1, Ordering::Relaxed);
        }
        if active && matches!(self.state.fault, Fault::Open) {
            return Err(io::Error::other("closed schema probe open"));
        }
        Ok(Cursor {
            inner: self.inner.scan(pattern).await?,
            state: self.state.clone(),
            fault: active.then_some(self.state.fault),
        })
    }
}
impl<C: TripleCursor<Term = u64, Error = io::Error>> TripleCursor for Cursor<C> {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        match self.fault {
            Some(Fault::Read) => return Err(io::Error::other("closed schema probe read")),
            Some(Fault::WrongRow) => {
                self.fault = None;
                let mut row = self.state.goal;
                row[2] = row[0];
                return Ok(Some(row));
            }
            _ => {}
        }
        let row = self.inner.next().await?;
        if row.is_none() {
            match self.fault {
                Some(Fault::Eof) => return Err(io::Error::other("closed schema probe EOF")),
                Some(Fault::Cancel) => self.state.cancel.store(true, Ordering::Relaxed),
                _ => {}
            }
        }
        Ok(row)
    }
}
struct Scratch {
    inner: source_support::Store,
    state: Arc<FaultState>,
}
impl ReasoningStore for Scratch {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Graph<<source_support::Store as ReasoningStore>::Snapshot>;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        self.inner.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<Self::Snapshot> {
        Ok(Graph {
            inner: self.inner.snapshot().await?,
            state: self.state.clone(),
        })
    }
    async fn contains(&mut self, row: &[u64; 3]) -> io::Result<bool> {
        self.inner.contains(row).await
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        self.inner.insert_inferred(inference).await
    }
    fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }
}

#[tokio::test]
async fn closure_probe_open_read_eof_malformed_and_cancel_errors_never_certify_absence() {
    for fault in [
        Fault::Open,
        Fault::Read,
        Fault::Eof,
        Fault::WrongRow,
        Fault::Cancel,
    ] {
        let (mut f, goal) = fixture();
        let source = f.store.snapshot().await.unwrap();
        let enabled = Arc::new(AtomicBool::new(false));
        let state = Arc::new(FaultState {
            goal,
            fault,
            enabled: enabled.clone(),
            queries: AtomicUsize::new(0),
            cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
        });
        let mut scratch = Scratch {
            inner: f.store,
            state: state.clone(),
        };
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        // Only the final closure probe is faulty: enable after ordinary selection EOF.
        let target = schema_fault_support::Graph::new(target, 2, false, Some(enabled));
        let result = checker(100000)
            .run(&source, &mut scratch, &target, &f.access)
            .await;
        assert_eq!(state.queries.load(Ordering::Relaxed), 1);
        match fault {
            Fault::Open => assert!(matches!(result, Err(Rdfs12FragmentError::Graph { .. }))),
            Fault::Read | Fault::Eof => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
            )),
            Fault::WrongRow => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::SchemaProbe { .. })
            )),
            Fault::Cancel => assert!(matches!(result, Err(Rdfs12FragmentError::Cancelled))),
        }
    }
}

#[tokio::test]
async fn late_target_eof_failure_or_backend_cancel_discards_pending_subclass_evidence() {
    for cancel in [false, true] {
        let (mut f, goal) = fixture();
        let source = f.store.snapshot().await.unwrap();
        let mut scratch = schema_fault_support::Store::new(f.store);
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        let target = schema_fault_support::Graph::new(
            target,
            3,
            !cancel,
            cancel.then(|| scratch.backend_cancel.clone()),
        );
        let result = checker(100000)
            .run(&source, &mut scratch, &target, &f.access)
            .await;
        if cancel {
            assert!(matches!(result, Err(Rdfs12FragmentError::Cancelled)));
        } else {
            assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
            ));
        }
    }
}

#[tokio::test]
async fn subclass_probe_work_cannot_reset_initial_state_or_matching_work() {
    let (mut f, goal) = fixture();
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([goal]).snapshot().await.unwrap();
    let Rdfs12SchemaOutcome::NotEntailed { report, .. } = checker(100000)
        .run(&source, &mut f.store, &target, &f.access)
        .await
        .unwrap()
    else {
        panic!("expected missing path")
    };
    for cap in [
        report.matching.steps,
        report.search_steps - 1,
        report.search_steps,
    ] {
        let (mut f, goal) = fixture();
        let source = f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        let result = checker(cap)
            .run(&source, &mut f.store, &target, &f.access)
            .await;
        if cap == report.search_steps {
            assert!(matches!(
                result.unwrap(),
                Rdfs12SchemaOutcome::NotEntailed { .. }
            ));
        } else {
            assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(EntailmentError::StepLimit))
            ));
        }
    }
}
