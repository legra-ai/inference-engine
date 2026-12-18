//! Pending semantic witnesses never hide incomplete literal or graph reads.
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
        LiteralError, LiteralReader, LiteralTermAccess, OccurrenceError, OccurrenceLimits,
        ReasoningStore, RunLimits,
    },
};
use rdf_structural_model::LiteralMetadata;
use source_support::{Access, Fixture};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn checker() -> Rdfs12SchemaEntailment {
    let u = |v| NonZeroU32::new(v).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(8), n(100), n(1000)),
            EntailmentLimits::new(u(1), u(1), u(1), n(1)),
            u(4096),
        ),
        RunLimits::new(u(1), n(1), n(1)),
    )
}
fn fixture() -> (Fixture, u64) {
    let mut f = Fixture::new();
    let a = f.iri("urn:literal-fault:a");
    let p = f.iri("urn:literal-fault:p");
    let bad = f.literal("\0");
    let late = f.literal("later");
    f.store.inner.asserted.extend([[a, p, bad], [a, p, late]]);
    (f, late)
}
#[derive(Clone, Copy)]
enum Fault {
    Open,
    Missing,
    Eof,
    Utf8,
    ReadContract,
    CancelAtEof,
}
struct FaultAccess<'a> {
    inner: &'a Access,
    key: u64,
    fault: Fault,
    cancel: Arc<AtomicBool>,
}
impl EntailmentTerms for FaultAccess<'_> {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, key: &u64) -> io::Result<bool> {
        self.inner.is_blank(key).await
    }
    async fn triple_term(&self, key: &u64) -> io::Result<Option<[u64; 3]>> {
        self.inner.triple_term(key).await
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.inner.is_cancelled()
    }
}
impl IriTermAccess for FaultAccess<'_> {
    type Iri<'a>
        = Arc<str>
    where
        Self: 'a;
    async fn iri<'a>(&'a self, key: &'a u64, max: NonZeroU32) -> io::Result<Option<Arc<str>>> {
        self.inner.iri(key, max).await
    }
}
struct Reader {
    inner: source_support::Reader,
    fault: Option<Fault>,
    cancel: Arc<AtomicBool>,
}
impl LiteralReader for Reader {
    type Error = io::Error;
    fn metadata(&self) -> LiteralMetadata<&str> {
        self.inner.metadata()
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.inner.is_cancelled()
    }
    async fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if matches!(self.fault, Some(Fault::ReadContract)) {
            return Ok(out.len() + 1);
        }
        let count = self.inner.read(out).await?;
        if matches!(self.fault, Some(Fault::Utf8)) && count > 0 {
            out[0] = 0xff;
        }
        if count == 0 {
            if matches!(self.fault, Some(Fault::Eof)) {
                return Err(io::Error::other("literal EOF read failed"));
            }
            if matches!(self.fault, Some(Fault::CancelAtEof)) {
                self.cancel.store(true, Ordering::Relaxed);
            }
        }
        Ok(count)
    }
}
impl LiteralTermAccess for FaultAccess<'_> {
    type Reader<'a>
        = Reader
    where
        Self: 'a;
    async fn open_literal(&self, key: &u64) -> io::Result<Option<Reader>> {
        let selected = *key == self.key;
        if selected && matches!(self.fault, Fault::Open) {
            return Err(io::Error::other("literal open failed"));
        }
        if selected && matches!(self.fault, Fault::Missing) {
            return Ok(None);
        }
        Ok(self.inner.open_literal(key).await?.map(|inner| Reader {
            inner,
            fault: selected.then_some(self.fault),
            cancel: self.cancel.clone(),
        }))
    }
}

#[tokio::test]
async fn late_literal_faults_dominate_an_earlier_complete_lexical_witness() {
    for fault in [
        Fault::Open,
        Fault::Missing,
        Fault::Eof,
        Fault::Utf8,
        Fault::ReadContract,
        Fault::CancelAtEof,
    ] {
        let (mut f, key) = fixture();
        let source = f.store.snapshot().await.unwrap();
        let access = FaultAccess {
            inner: &f.access,
            key,
            fault,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let result = checker().check_consistency(&source, &access, 100).await;
        match fault {
            Fault::Open => assert!(matches!(result, Err(Rdfs12FragmentError::Metadata { .. }))),
            Fault::Missing => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::MissingLiteral { .. })
            )),
            Fault::Eof => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Literal {
                    error: LiteralError::Storage(_),
                    ..
                })
            )),
            Fault::Utf8 => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Literal {
                    error: LiteralError::Utf8 { .. },
                    ..
                })
            )),
            Fault::ReadContract => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Literal {
                    error: LiteralError::ReadContract,
                    ..
                })
            )),
            Fault::CancelAtEof => assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Cancelled)
                    | Err(Rdfs12FragmentError::Literal {
                        error: LiteralError::Cancelled,
                        ..
                    })
            )),
        }
        assert!(f.store.inner.inferred.is_empty());
    }
}

#[tokio::test]
async fn source_eof_failure_and_cancellation_dominate_a_pending_inconsistency() {
    for failure in [false, true] {
        let (mut f, _) = fixture();
        let graph = schema_fault_support::Graph::new(
            f.store.snapshot().await.unwrap(),
            1,
            failure,
            (!failure).then(|| f.store.inner.cancel_signal.as_ref().unwrap().clone()),
        );
        assert!(matches!(
            checker().check_consistency(&graph, &f.access, 100).await,
            Err(Rdfs12FragmentError::Cancelled)
                | Err(Rdfs12FragmentError::Traversal(OccurrenceError::Storage(_)))
                | Err(Rdfs12FragmentError::Traversal(OccurrenceError::Cancelled))
        ));
        assert_eq!(graph.scans.load(Ordering::Relaxed), 1);
    }
}

fn numeric_checker() -> Rdfs12SchemaEntailment {
    let config = source_support::config();
    let u = |n| NonZeroU32::new(n).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            config.traversal,
            EntailmentLimits::new(u(8), u(8), u(16), NonZeroU64::new(100000).unwrap()),
            config.iri_bytes,
        ),
        config.structural,
    )
}
fn numeric_fixture() -> (Fixture, u64) {
    let mut f = Fixture::new();
    let a = f.iri("urn:numeric-fault:a");
    let p = f.iri("urn:numeric-fault:p");
    let metadata = rdf_structural_model::Literal::typed(
        "",
        iri_rfc3987::Iri::parse("http://www.w3.org/2001/XMLSchema#integer")
            .unwrap()
            .into(),
    )
    .unwrap();
    let bad = f.literal_metadata("flargh", metadata.metadata().clone());
    let late = f.literal_metadata("01", metadata.metadata().clone());
    f.store.inner.asserted.extend([[a, p, bad], [a, p, late]]);
    (f, late)
}
#[tokio::test]
async fn selected_numeric_model_keeps_late_metadata_payload_and_cancellation_errors_fatal() {
    use inference_engine::entailment::NumericValueLimits;
    use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
    for fault in [
        Fault::Open,
        Fault::Missing,
        Fault::Eof,
        Fault::Utf8,
        Fault::ReadContract,
        Fault::CancelAtEof,
    ] {
        let (mut f, key) = numeric_fixture();
        let source = f.store.snapshot().await.unwrap();
        let access = FaultAccess {
            inner: &f.access,
            key,
            fault,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        assert!(
            numeric_checker()
                .check_numeric_consistency(
                    &source,
                    &access,
                    &[N::Xsd(Xd::Integer)],
                    NumericValueLimits::new(32768, 1000000).unwrap()
                )
                .await
                .is_err()
        );
        assert!(f.store.inner.inferred.is_empty());
    }
}
#[tokio::test]
async fn selected_numeric_model_requires_source_eof_after_a_pending_lexical_witness() {
    use inference_engine::entailment::NumericValueLimits;
    use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
    for failure in [false, true] {
        let (mut f, _) = numeric_fixture();
        let graph = schema_fault_support::Graph::new(
            f.store.snapshot().await.unwrap(),
            1,
            failure,
            (!failure).then(|| f.store.inner.cancel_signal.as_ref().unwrap().clone()),
        );
        assert!(
            numeric_checker()
                .check_numeric_consistency(
                    &graph,
                    &f.access,
                    &[N::Xsd(Xd::Integer)],
                    NumericValueLimits::new(32768, 1000000).unwrap()
                )
                .await
                .is_err()
        );
        assert_eq!(graph.scans.load(Ordering::Relaxed), 1);
    }
}
