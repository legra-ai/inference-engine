//! Bound backend probes are authoritative; a bad row cannot masquerade as no match.
#[allow(dead_code)]
mod support;
use inference_engine::reasoning::{
    DatatypeConflict, DatatypeConflictLimits, DatatypeConflictSink, ExecutionProfile, Inference,
    LiteralRole, PropositionLimits, Rdf12DatatypeConflictChecker, Rdf12PropositionConstructor,
    Rdf12TripleTermStore, Reasoner, ReasoningError, ReasoningStore, TripleCursor, TripleSource,
};
use std::{io, num::NonZeroU64};

struct Diagnostics(usize);
impl DatatypeConflictSink for Diagnostics {
    type Term = u64;
    type Error = io::Error;
    async fn record(&mut self, _: DatatypeConflict<u64>) -> io::Result<()> {
        self.0 += 1;
        Ok(())
    }
}

struct BadStore(support::Store);
struct BadSnapshot(support::Snapshot);
struct BadCursor {
    inner: <support::Snapshot as TripleSource>::Cursor,
    pattern: [Option<u64>; 3],
}
impl TripleSource for BadSnapshot {
    type Term = u64;
    type Error = io::Error;
    type Cursor = BadCursor;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<BadCursor> {
        Ok(BadCursor {
            inner: self.0.scan(pattern).await?,
            pattern,
        })
    }
}
impl TripleCursor for BadCursor {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        let Some(mut row) = self.inner.next().await? else {
            return Ok(None);
        };
        if let Some(index) = self.pattern.iter().position(Option::is_some) {
            row[index] = 999_999;
        }
        Ok(Some(row))
    }
}
impl ReasoningStore for BadStore {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = BadSnapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        self.0.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<BadSnapshot> {
        Ok(BadSnapshot(self.0.snapshot().await?))
    }
    async fn contains(&mut self, triple: &[u64; 3]) -> io::Result<bool> {
        self.0.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        self.0.insert_inferred(inference).await
    }
    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}
impl Rdf12TripleTermStore for BadStore {
    async fn resolve_triple_term(&mut self, triple: [u64; 3]) -> io::Result<u64> {
        self.0.resolve_triple_term(triple).await
    }
}

#[tokio::test]
async fn structural_rules_fail_when_a_backend_violates_a_bound_probe() {
    let mut store = BadStore(support::Store::new([[10, 2, 11], [20, 1, 10]]));
    let result = Reasoner::new(
        ExecutionProfile::RdfsSubclass,
        support::limits(100, 20, 10000),
    )
    .run(&mut store)
    .await;
    assert!(
        matches!(result, Err(ReasoningError::InvalidProbe)),
        "bad probes must abort: {result:?}"
    );
    assert!(store.0.inferred.is_empty());
}

#[tokio::test]
async fn proposition_rules_fail_instead_of_treating_bad_typing_probes_as_absent() {
    let mut inner = support::Store::new([]);
    let property = inner.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property");
    let resource = inner.iri("http://www.w3.org/2000/01/rdf-schema#Resource");
    inner
        .asserted
        .extend([[20, 1, property], [10, 1, resource]]);
    let mut store = BadStore(inner);
    let result = Rdf12PropositionConstructor::new(PropositionLimits::new(
        NonZeroU64::new(10).unwrap(),
        NonZeroU64::new(100).unwrap(),
    ))
    .run(&mut store)
    .await;
    assert!(
        matches!(result, Err(ReasoningError::InvalidProbe)),
        "bad probes must abort: {result:?}"
    );
    assert!(store.0.constructed.is_empty());
}

#[tokio::test]
async fn conflict_rules_cannot_silently_hide_a_broken_bound_probe() {
    let mut inner = support::Store::new([]);
    let string = inner.iri("http://www.w3.org/2001/XMLSchema#string");
    let lang = inner.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#langString");
    inner.asserted.extend([[10, 1, string], [10, 1, lang]]);
    let mut store = BadStore(inner);
    let mut diagnostics = Diagnostics(0);
    let result = Rdf12DatatypeConflictChecker::new(DatatypeConflictLimits::new(
        NonZeroU64::new(10).unwrap(),
        NonZeroU64::new(100).unwrap(),
    ))
    .run(&mut store, LiteralRole::Source, &mut diagnostics)
    .await;
    assert!(
        matches!(
            result,
            Err(
                inference_engine::reasoning::DatatypeConflictError::Execution(
                    ReasoningError::InvalidProbe
                )
            )
        ),
        "bad probes must abort: {result:?}"
    );
    assert_eq!(diagnostics.0, 0);
}
