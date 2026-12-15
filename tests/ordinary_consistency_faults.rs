//! Incomplete source admission never certifies model existence.
#[allow(dead_code)]
mod schema_fault_support;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, EntailmentTerms, IriTermAccess, Rdfs12FragmentError,
        Rdfs12FragmentLimits, Rdfs12SchemaEntailment,
    },
    reasoning::{
        LiteralTermAccess, OccurrenceError, OccurrenceLimits, ReasoningStore, RunLimits,
        TripleSource,
    },
};
use schema_fault_support::Graph;
use source_support::{Access, Fixture, MemoryStore};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    sync::{Arc, atomic::Ordering},
};

fn checker(depth: u32, appearances: u64, steps: u64) -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(depth), n(appearances), n(steps)),
            EntailmentLimits::new(u(1), u(1), u(1), n(1)),
            u(4096),
        ),
        RunLimits::new(u(1), n(1), n(1)),
    )
}
fn fixture() -> (Fixture, u64) {
    let mut f = Fixture::new();
    let a = f.iri("urn:late:a");
    let p = f.iri("urn:late:p");
    let b = f.iri("urn:late:b");
    f.store.inner.asserted.extend([[a, p, a], [a, p, b]]);
    (f, b)
}
type Snapshot = <MemoryStore as ReasoningStore>::Snapshot;
struct OpenFailure;
impl TripleSource for OpenFailure {
    type Term = u64;
    type Error = io::Error;
    type Cursor = <Snapshot as TripleSource>::Cursor;
    async fn scan(&self, _: [Option<u64>; 3]) -> io::Result<Self::Cursor> {
        Err(io::Error::other("opening selected source failed"))
    }
}

#[tokio::test]
async fn opening_and_final_eof_failures_are_errors_even_after_valid_rows() {
    let (mut f, _) = fixture();
    assert!(matches!(
        checker(8, 100, 1000)
            .check_consistency(&OpenFailure, &f.access, 1_000_000)
            .await,
        Err(Rdfs12FragmentError::Graph { .. })
    ));
    let graph = Graph::new(f.store.snapshot().await.unwrap(), 1, true, None);
    assert!(matches!(
        checker(8, 100, 1000)
            .check_consistency(&graph, &f.access, 1_000_000)
            .await,
        Err(Rdfs12FragmentError::Traversal(OccurrenceError::Storage(_)))
    ));
    assert_eq!(graph.scans.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn cancellation_at_entry_and_after_final_eof_never_returns_consistent() {
    for entry in [false, true] {
        let (mut f, _) = fixture();
        let graph = Graph::new(
            f.store.snapshot().await.unwrap(),
            1,
            false,
            Some(f.store.inner.cancel_signal.as_ref().unwrap().clone()),
        );
        if entry {
            f.cancel();
        }
        assert!(matches!(
            checker(8, 100, 1000)
                .check_consistency(&graph, &f.access, 1_000_000)
                .await,
            Err(Rdfs12FragmentError::Cancelled)
                | Err(Rdfs12FragmentError::Traversal(OccurrenceError::Cancelled))
        ));
        assert_eq!(graph.scans.load(Ordering::Relaxed), usize::from(!entry));
    }
}

#[derive(Clone, Copy)]
enum Fault {
    Iri,
    Oversize,
    Missing,
    Blank,
    Decomposition,
}
struct FaultAccess<'a> {
    inner: &'a Access,
    key: u64,
    fault: Fault,
}
impl EntailmentTerms for FaultAccess<'_> {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, key: &u64) -> io::Result<bool> {
        if *key == self.key && matches!(self.fault, Fault::Blank) {
            return Err(io::Error::other("late blank classification failed"));
        }
        self.inner.is_blank(key).await
    }
    async fn triple_term(&self, key: &u64) -> io::Result<Option<[u64; 3]>> {
        if *key == self.key && matches!(self.fault, Fault::Decomposition) {
            return Err(io::Error::other("late term decomposition failed"));
        }
        self.inner.triple_term(key).await
    }
    fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }
}
impl IriTermAccess for FaultAccess<'_> {
    type Iri<'a>
        = Arc<str>
    where
        Self: 'a;
    async fn iri<'a>(&'a self, key: &'a u64, maximum: NonZeroU32) -> io::Result<Option<Arc<str>>> {
        if *key == self.key {
            match self.fault {
                Fault::Iri => return Err(io::Error::other("late IRI access failed")),
                Fault::Oversize => {
                    // bounded: exactly one byte beyond the fixture's fixed 4096-byte cap.
                    return Ok(Some(Arc::from("x".repeat(4097))));
                }
                Fault::Missing | Fault::Blank => return Ok(None),
                Fault::Decomposition => {}
            }
        }
        self.inner.iri(key, maximum).await
    }
}
impl LiteralTermAccess for FaultAccess<'_> {
    type Reader<'a>
        = source_support::Reader
    where
        Self: 'a;
    async fn open_literal<'a>(&'a self, key: &u64) -> io::Result<Option<Self::Reader<'a>>> {
        self.inner.open_literal(key).await
    }
}

#[tokio::test]
async fn late_authoritative_metadata_faults_cannot_certify_a_model() {
    for fault in [
        Fault::Iri,
        Fault::Oversize,
        Fault::Missing,
        Fault::Blank,
        Fault::Decomposition,
    ] {
        let (mut f, key) = fixture();
        let source = f.store.snapshot().await.unwrap();
        let access = FaultAccess {
            inner: &f.access,
            key,
            fault,
        };
        let result = checker(8, 100, 1000)
            .check_consistency(&source, &access, 1_000_000)
            .await;
        match fault {
            Fault::Iri | Fault::Blank => {
                assert!(matches!(result, Err(Rdfs12FragmentError::Metadata { .. })))
            }
            Fault::Oversize => assert!(matches!(result, Err(Rdfs12FragmentError::IriLimit { .. }))),
            Fault::Missing => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::MissingLiteral { .. })
            )),
            Fault::Decomposition => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Traversal(OccurrenceError::Storage(_)))
            )),
        }
    }
}

#[tokio::test]
async fn occurrence_work_and_depth_limits_are_failures_not_consistency() {
    let (mut f, key) = fixture();
    let quote = f.quoted([key, key, key]).await;
    f.store.inner.asserted.insert([key, key, quote]);
    let source = f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker(8, 3, 1000)
            .check_consistency(&source, &f.access, 1_000_000)
            .await,
        Err(Rdfs12FragmentError::Traversal(
            OccurrenceError::OccurrenceLimit
        ))
    ));
    assert!(matches!(
        checker(8, 100, 4)
            .check_consistency(&source, &f.access, 1_000_000)
            .await,
        Err(Rdfs12FragmentError::Traversal(OccurrenceError::StepLimit))
    ));
    assert!(matches!(
        checker(1, 100, 1000)
            .check_consistency(&source, &f.access, 1_000_000)
            .await,
        Err(Rdfs12FragmentError::Traversal(OccurrenceError::DepthLimit))
    ));
}
