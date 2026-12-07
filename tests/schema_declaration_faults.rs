//! Late probe/target failures and shared budgets cannot become schema refutations.
#[allow(dead_code)]
mod declaration_support;
#[allow(dead_code)]
mod schema_fault_support;
#[allow(dead_code)]
mod source_support;
use declaration_support::{Declarations, checker};
use inference_engine::{
    entailment::{
        EntailmentError, EntailmentTerms, IriTermAccess, Rdfs12FragmentError, Rdfs12SchemaOutcome,
    },
    reasoning::{ReasoningStore, TripleCursor, TripleSource},
};
use source_support::MemoryStore;
use std::{
    io,
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy)]
enum Fault {
    Open,
    Read,
    Eof,
    WrongRow,
    Cancel,
}
struct Source<S> {
    inner: S,
    goal: [u64; 3],
    fault: Fault,
    cancel: Arc<AtomicBool>,
    probes: AtomicUsize,
    trigger: usize,
}
struct Cursor<C> {
    inner: C,
    fault: Option<Fault>,
    goal: [u64; 3],
    cancel: Arc<AtomicBool>,
}
impl<S: TripleSource<Term = u64, Error = io::Error>> TripleSource for Source<S> {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Self::Cursor> {
        let triggered = pattern == self.goal.map(Some)
            && self.probes.fetch_add(1, Ordering::Relaxed) + 1 == self.trigger;
        if triggered && matches!(self.fault, Fault::Open) {
            return Err(io::Error::other("probe open"));
        }
        Ok(Cursor {
            inner: self.inner.scan(pattern).await?,
            fault: triggered.then_some(self.fault),
            goal: self.goal,
            cancel: self.cancel.clone(),
        })
    }
}
impl<C: TripleCursor<Term = u64, Error = io::Error>> TripleCursor for Cursor<C> {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        match self.fault {
            Some(Fault::Read) => return Err(io::Error::other("probe read")),
            Some(Fault::WrongRow) => {
                self.fault = None;
                let mut row = self.goal;
                row[2] = row[0];
                return Ok(Some(row));
            }
            _ => {}
        }
        let row = self.inner.next().await?;
        if row.is_none() {
            match self.fault {
                Some(Fault::Eof) => return Err(io::Error::other("probe EOF")),
                Some(Fault::Cancel) => self.cancel.store(true, Ordering::Relaxed),
                _ => {}
            }
        }
        Ok(row)
    }
}

#[tokio::test]
async fn source_probe_open_read_eof_malformed_and_cancel_failures_never_certify_absence() {
    for fault in [
        Fault::Open,
        Fault::Read,
        Fault::Eof,
        Fault::WrongRow,
        Fault::Cancel,
    ] {
        let mut d = Declarations::new("domain");
        let goal = [d.p, d.relation, d.b];
        let source = Source {
            inner: d.f.store.snapshot().await.unwrap(),
            goal,
            fault,
            cancel: d.f.store.inner.cancel_signal.as_ref().unwrap().clone(),
            probes: AtomicUsize::new(0),
            trigger: 1,
        };
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        let result = checker(100000)
            .run(&source, &mut d.f.store, &target, &d.f.access)
            .await;
        match fault {
            Fault::Open => assert!(matches!(result, Err(Rdfs12FragmentError::Graph { .. }))),
            Fault::Read | Fault::Eof => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
            )),
            Fault::WrongRow => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::DeclarationProbe { .. })
            )),
            Fault::Cancel => assert!(matches!(result, Err(Rdfs12FragmentError::Cancelled))),
        }
    }
}

#[tokio::test]
async fn an_existing_pair_still_requires_the_declaration_probe_to_reach_eof() {
    let mut d = Declarations::new("domain");
    let goal = [d.p, d.relation, d.a];
    let source = Source {
        inner: d.f.store.snapshot().await.unwrap(),
        goal,
        fault: Fault::Eof,
        cancel: d.f.store.inner.cancel_signal.as_ref().unwrap().clone(),
        probes: AtomicUsize::new(0),
        trigger: 2,
    };
    let target = MemoryStore::new([goal]).snapshot().await.unwrap();
    assert!(matches!(
        checker(100000)
            .run(&source, &mut d.f.store, &target, &d.f.access)
            .await,
        Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
    ));
    assert_eq!(source.probes.load(Ordering::Relaxed), 2);
}

#[derive(Clone, Copy)]
enum MetadataFault {
    Error,
    Missing,
    OverCap,
}
struct Metadata<'a> {
    inner: &'a source_support::Access,
    key: u64,
    enabled: Arc<AtomicBool>,
    fault: MetadataFault,
}
impl EntailmentTerms for Metadata<'_> {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, term: &u64) -> io::Result<bool> {
        self.inner.is_blank(term).await
    }
    async fn triple_term(&self, term: &u64) -> io::Result<Option<[u64; 3]>> {
        self.inner.triple_term(term).await
    }
    fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }
}
impl IriTermAccess for Metadata<'_> {
    type Iri<'a>
        = Arc<str>
    where
        Self: 'a;
    async fn iri<'a>(
        &'a self,
        term: &'a u64,
        maximum: NonZeroU32,
    ) -> io::Result<Option<Self::Iri<'a>>> {
        if *term == self.key && self.enabled.load(Ordering::Relaxed) {
            return match self.fault {
                MetadataFault::Error => Err(io::Error::other("post-admission predicate metadata")),
                MetadataFault::Missing => Ok(None),
                MetadataFault::OverCap => {
                    assert!(maximum.get() <= 4096);
                    // bounded: one synthetic over-cap IRI of at most 4097 bytes.
                    Ok(Some(Arc::from("x".repeat(maximum.get() as usize + 1))))
                }
            };
        }
        self.inner.iri(term, maximum).await
    }
}
#[tokio::test]
async fn post_admission_predicate_metadata_errors_missing_and_oversize_abort() {
    for fault in [
        MetadataFault::Error,
        MetadataFault::Missing,
        MetadataFault::OverCap,
    ] {
        let mut d = Declarations::new("range");
        let enabled = Arc::new(AtomicBool::new(false));
        let access = Metadata {
            inner: &d.f.access,
            key: d.relation,
            enabled: enabled.clone(),
            fault,
        };
        let source = d.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([[d.p, d.relation, d.b]])
            .snapshot()
            .await
            .unwrap();
        // Enable the metadata fault only after admission and ordinary selection EOF.
        let target = schema_fault_support::Graph::new(target, 2, false, Some(enabled));
        let result = checker(100000)
            .run(&source, &mut d.f.store, &target, &access)
            .await;
        match fault {
            MetadataFault::Error => {
                assert!(matches!(result, Err(Rdfs12FragmentError::Metadata { .. })))
            }
            MetadataFault::Missing => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(
                    EntailmentError::TargetSelectionMetadata
                ))
            )),
            MetadataFault::OverCap => {
                assert!(matches!(result, Err(Rdfs12FragmentError::IriLimit { .. })))
            }
        }
    }
}
#[tokio::test]
async fn target_eof_failure_or_backend_cancellation_discards_pending_declaration_evidence() {
    for cancel in [false, true] {
        let mut d = Declarations::new("range");
        let source = d.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([[d.p, d.relation, d.b]])
            .snapshot()
            .await
            .unwrap();
        let mut scratch = schema_fault_support::Store::new(d.f.store);
        // Admission, ordinary selection, then declaration search.
        let target = schema_fault_support::Graph::new(
            target,
            3,
            !cancel,
            cancel.then(|| scratch.backend_cancel.clone()),
        );
        let result = checker(100000)
            .run(&source, &mut scratch, &target, &d.f.access)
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
async fn declaration_probe_and_matching_cannot_reset_the_work_budget() {
    let mut d = Declarations::new("domain");
    let goal = [d.p, d.relation, d.b];
    let Rdfs12SchemaOutcome::NotEntailed { report, .. } = d.decide([goal]).await else {
        panic!("missing declaration")
    };
    for cap in [report.matching.steps, report.search_steps - 1] {
        let mut d = Declarations::new("domain");
        let source = d.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        assert!(matches!(
            checker(cap)
                .run(&source, &mut d.f.store, &target, &d.f.access)
                .await,
            Err(Rdfs12FragmentError::Search(EntailmentError::StepLimit))
        ));
    }
    let mut d = Declarations::new("domain");
    let source = d.f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([goal]).snapshot().await.unwrap();
    assert!(matches!(
        checker(report.search_steps)
            .run(&source, &mut d.f.store, &target, &d.f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}
