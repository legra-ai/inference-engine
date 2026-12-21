//! Shared configuration and decisions for tests of the materialized RDFS closure.
pub mod case;
use super::source_support::{self, Access, Diagnostics, Fixture, MemoryStore, Store};
use inference_engine::{
    entailment::{
        EntailmentError, EntailmentLimits, NumericProofOutcome, NumericProofSearch,
        NumericValueError, NumericValueLimits, Rdf12SelectedMap, Rdfs12Closure,
        Rdfs12ClosureConfig, Rdfs12ClosureError, Rdfs12ClosureOutcome, Rdfs12Finding,
        Rdfs12FindingSink, Rdfs12PropositionView, Rdfs12TolerantReport, ValueModelLimits,
    },
    reasoning::{
        LiteralRuleSelection, Rdf12SourceDiagnostic, ReasoningStore, TripleCursor, TripleSource,
    },
};
use std::{
    collections::BTreeSet,
    io,
    num::{NonZeroU32, NonZeroU64},
};

pub type Triple = [u64; 3];
fn n(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}
fn u(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap()
}

pub fn values() -> NumericValueLimits {
    NumericValueLimits::new(32_768, 10_000_000).unwrap()
}
pub fn models() -> ValueModelLimits {
    ValueModelLimits::new(u(64), u(64), n(4096), n(10_000))
}
pub fn search() -> EntailmentLimits {
    EntailmentLimits::new(u(128), u(128), u(256), n(20_000_000))
}
pub fn config() -> Rdfs12ClosureConfig {
    let source = source_support::config();
    Rdfs12ClosureConfig {
        axioms: n(512),
        structural: source.structural,
        traversal: source.traversal,
        inspection: source.inspection,
        literals: source.literals,
        iri_bytes: source.iri_bytes,
    }
}
pub fn closure(selected: LiteralRuleSelection) -> Rdfs12Closure {
    Rdfs12Closure::new(config()).with_selected(Rdf12SelectedMap::new(
        selected,
        values(),
        n(10_000_000),
        models(),
    ))
}

/// Close the fixture's store and return the outcome with its diagnostics.
pub async fn close(
    fixture: &mut Fixture,
    selected: LiteralRuleSelection,
) -> Result<
    (Rdfs12ClosureOutcome, Vec<Rdf12SourceDiagnostic<u64>>),
    Rdfs12ClosureError<u64, io::Error>,
> {
    let mut diagnostics = Diagnostics::default();
    let outcome = closure(selected)
        .run(&mut fixture.store, &fixture.access, &mut diagnostics)
        .await?;
    Ok((outcome, diagnostics.0))
}

/// Distinct findings; the flag makes the sink fail.
#[derive(Default)]
pub struct Findings(pub Vec<Rdfs12Finding<u64>>, pub bool);
impl Rdfs12FindingSink for Findings {
    type Term = u64;
    type Error = io::Error;
    async fn record(&mut self, finding: Rdfs12Finding<u64>) -> io::Result<()> {
        if self.1 {
            return Err(io::Error::other("finding sink failed"));
        }
        assert!(self.0.len() < 1000); // bounded: authored fixtures.
        if !self.0.contains(&finding) {
            self.0.push(finding);
        }
        Ok(())
    }
}

/// Close the fixture's store in spite of datatype errors.
pub async fn repair(
    fixture: &mut Fixture,
    selected: LiteralRuleSelection,
) -> (Rdfs12TolerantReport, Vec<Rdfs12Finding<u64>>) {
    let mut findings = Findings::default();
    let report = closure(selected)
        .run_tolerant(&mut fixture.store, &fixture.access, &mut findings)
        .await
        .unwrap();
    assert_eq!(report.findings == 0, findings.0.is_empty());
    (report, findings.0)
}

/// Whether `target` matches the closed store, with triple-term typings derived
/// on demand and literals compared by value.
pub async fn matches(
    store: &mut Store,
    access: &Access,
    target: impl IntoIterator<Item = Triple>,
    selected: LiteralRuleSelection,
) -> bool {
    let target = MemoryStore::new(target).snapshot().await.unwrap();
    let snapshot = store.snapshot().await.unwrap();
    let view = Rdfs12PropositionView::open(store, &snapshot, access)
        .await
        .unwrap();
    let outcome = NumericProofSearch::new(selected, search(), values())
        .check(&view, &target, access)
        .await;
    match outcome {
        Ok(outcome) => matches!(outcome, NumericProofOutcome::Proved(_)),
        // Every source literal is well-typed, so this one is in the target, which
        // then has no model.
        Err(EntailmentError::Storage(NumericValueError::Lexical(_))) => false,
        Err(error) => panic!("{error}"),
    }
}

/// Every row of the closure, with the derived triple-term rows when requested.
pub async fn rows(fixture: &mut Fixture, propositions: bool) -> BTreeSet<Triple> {
    let snapshot = fixture.store.snapshot().await.unwrap();
    if !propositions {
        return collect(&snapshot, [None; 3]).await;
    }
    let view = Rdfs12PropositionView::open(&mut fixture.store, &snapshot, &fixture.access)
        .await
        .unwrap();
    collect(&view, [None; 3]).await
}

// bounded: fixture stores hold at most 4096 tuples.
pub async fn collect<S>(source: &S, pattern: [Option<u64>; 3]) -> BTreeSet<Triple>
where
    S: TripleSource<Term = u64, Error = io::Error>,
{
    let mut cursor = source.scan(pattern).await.unwrap();
    let mut rows = BTreeSet::new();
    while let Some(row) = cursor.next().await.unwrap() {
        rows.insert(row);
    }
    rows
}
