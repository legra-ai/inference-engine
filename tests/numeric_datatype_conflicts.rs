//! Selected shared contradictions retain exact premises and never certify consistency.
#[allow(dead_code)]
mod source_support;
use inference_engine::reasoning::{
    DatatypeConflictError, DatatypeConflictLimits, LiteralRole, NumericDatatypeConflict,
    NumericDatatypeConflictChecker, NumericDatatypeConflictSink,
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::Fixture;
use std::{io, num::NonZeroU64};
#[derive(Default)]
struct Sink(Vec<NumericDatatypeConflict<u64>>);
impl NumericDatatypeConflictSink for Sink {
    type Term = u64;
    type Error = io::Error;
    async fn record(&mut self, d: NumericDatatypeConflict<u64>) -> io::Result<()> {
        assert!(self.0.len() < 4);
        self.0.push(d);
        Ok(())
    }
}
fn limit(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).unwrap()
}
fn checker(selected: &[N]) -> NumericDatatypeConflictChecker {
    NumericDatatypeConflictChecker::new(
        selected,
        DatatypeConflictLimits::new(limit(4), limit(10000)),
    )
}
fn types(f: &mut Fixture, member: u64, numeric: N, other: &str) {
    let n = f.iri(numeric.iri());
    let d = f.iri(other);
    f.store
        .inner
        .asserted
        .extend([[member, 1, n], [member, 1, d]]);
}
#[tokio::test]
async fn only_selected_disjoint_pairs_emit_exact_key_witnesses() {
    let mut f = Fixture::new();
    let member = f.iri("urn:member");
    types(
        &mut f,
        member,
        N::Xsd(Xd::Integer),
        "http://www.w3.org/2001/XMLSchema#string",
    );
    let mut sink = Sink::default();
    let result = checker(&[N::Xsd(Xd::Integer)])
        .run(&mut f.store, LiteralRole::Source, &mut sink)
        .await
        .unwrap();
    assert_eq!(result.diagnostics, 1);
    assert_eq!(sink.0[0].member, member);
    assert_eq!(sink.0[0].premises[0][0], member);
    assert_eq!(sink.0[0].premises[1][0], member);
    let json = serde_json::to_vec(&sink.0[0]).unwrap();
    assert_eq!(
        serde_json::from_slice::<NumericDatatypeConflict<u64>>(&json).unwrap(),
        sink.0[0]
    );
    let bytes = postcard::to_allocvec(&sink.0[0]).unwrap();
    assert_eq!(
        postcard::from_bytes::<NumericDatatypeConflict<u64>>(&bytes).unwrap(),
        sink.0[0]
    );
    assert!(f.store.inner.inferred.is_empty());
    let mut f = Fixture::new();
    let member = f.iri("urn:member");
    types(
        &mut f,
        member,
        N::Xsd(Xd::Integer),
        N::Xsd(Xd::Decimal).iri(),
    );
    assert_eq!(
        checker(&[N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)])
            .run(&mut f.store, LiteralRole::Source, &mut Sink::default())
            .await
            .unwrap()
            .diagnostics,
        0
    );
    types(
        &mut f,
        member,
        N::Xsd(Xd::Decimal),
        "http://www.w3.org/2001/XMLSchema#string",
    );
    assert_eq!(
        checker(&[N::Xsd(Xd::Decimal)])
            .run(&mut f.store, LiteralRole::Source, &mut Sink::default())
            .await
            .unwrap()
            .diagnostics,
        1
    );
}
#[tokio::test]
async fn late_eof_and_output_limits_invalidate_pending_diagnostics() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    types(
        &mut f,
        a,
        N::Xsd(Xd::Integer),
        "http://www.w3.org/2001/XMLSchema#string",
    );
    f.store.inner.fail_cursor = true;
    let mut sink = Sink::default();
    assert!(
        checker(&[N::Xsd(Xd::Integer)])
            .run(&mut f.store, LiteralRole::Source, &mut sink)
            .await
            .is_err()
    );
    assert_eq!(sink.0.len(), 1);
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let b = f.iri("urn:b");
    types(
        &mut f,
        a,
        N::Xsd(Xd::Integer),
        "http://www.w3.org/2001/XMLSchema#string",
    );
    types(
        &mut f,
        b,
        N::Xsd(Xd::Integer),
        "http://www.w3.org/2001/XMLSchema#string",
    );
    let checker = NumericDatatypeConflictChecker::new(
        &[N::Xsd(Xd::Integer)],
        DatatypeConflictLimits::new(limit(1), limit(1000)),
    );
    let mut sink = Sink::default();
    assert!(matches!(
        checker
            .run(&mut f.store, LiteralRole::Source, &mut sink)
            .await,
        Err(DatatypeConflictError::DiagnosticsLimitExceeded)
    ));
    assert_eq!(sink.0.len(), 1);
}
#[tokio::test]
async fn target_context_and_unselected_classes_cannot_manufacture_source_conflicts() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    types(
        &mut f,
        a,
        N::Xsd(Xd::Decimal),
        "http://www.w3.org/2001/XMLSchema#string",
    );
    assert_eq!(
        checker(&[N::Xsd(Xd::Integer)])
            .run(&mut f.store, LiteralRole::Source, &mut Sink::default())
            .await
            .unwrap()
            .diagnostics,
        0
    );
    assert!(matches!(
        checker(&[N::Xsd(Xd::Decimal)])
            .run(
                &mut f.store,
                LiteralRole::TargetContext,
                &mut Sink::default()
            )
            .await,
        Err(DatatypeConflictError::WrongRole)
    ));
}
