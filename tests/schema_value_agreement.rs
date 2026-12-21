//! RDFS value cases agree with the RDF regime's value assignments.
//!
//! Without declarations, RDFS adds no ordinary triple or datatype typing to an RDF
//! model of these graphs, so both regimes must give the same verdict. The RDF
//! procedure matches over one closure; the RDFS procedure closes every case.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdf12Entailment, Rdf12EntailmentConfig,
        Rdf12EntailmentOutcome, Rdf12SelectedMap, Rdfs12FragmentLimits, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome, ValueModelLimits,
    },
    reasoning::{LiteralRuleSelection, OccurrenceLimits, ReasoningStore, RunLimits},
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::{Diagnostics, Fixture, MemoryStore, config};
use std::num::{NonZeroU32, NonZeroU64};

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SELECTED: [Xd; 8] = [
    Xd::Boolean,
    Xd::YearMonthDuration,
    Xd::DayTimeDuration,
    Xd::Integer,
    Xd::NegativeInteger,
    Xd::NonNegativeInteger,
    Xd::NonPositiveInteger,
    Xd::Byte,
];
type Triple = [u64; 3];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Verdict {
    Entailed,
    NotEntailed,
    Inconsistent,
}

/// A deterministic generator (xorshift), so a failing seed is reproducible.
struct Random(u64);
impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % bound as u64).unwrap()
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

struct Graphs {
    source: Vec<Triple>,
    target: Vec<Triple>,
}
impl Graphs {
    /// Small graphs with few names, so equalities and shared blanks matter.
    fn generate(f: &mut Fixture, seed: u64) -> Self {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let ty = f.iri(TYPE);
        let edges = [f.iri("urn:e"), f.iri("urn:f")];
        let names = ["a", "b", "c", "d"].map(|n| f.iri(&format!("urn:{n}")));
        let blanks = ["x", "y"].map(|b| f.blank(1, b).unwrap());
        // One or two related datatypes keep many graphs consistent.
        let family = random.pick(&[&SELECTED[..1], &SELECTED[1..3], &SELECTED[3..]]);
        let classes: Vec<u64> = family.iter().map(|d| f.iri(d.iri())).collect();
        let mut source = Vec::new();
        for _ in 0..2 + random.below(4) {
            source.push([random.pick(&names), ty, random.pick(&classes)]);
        }
        for _ in 0..1 + random.below(5) {
            source.push([
                random.pick(&names),
                random.pick(&edges),
                random.pick(&names),
            ]);
        }
        let terms = [names[0], names[1], blanks[0], blanks[1], blanks[0]];
        let mut target = Vec::new();
        for _ in 0..1 + random.below(3) {
            target.push([
                random.pick(&terms),
                random.pick(&edges),
                random.pick(&terms),
            ]);
        }
        for _ in 0..random.below(3) {
            target.push([random.pick(&terms), ty, random.pick(&classes)]);
        }
        Self { source, target }
    }
}

fn models() -> ValueModelLimits {
    let n = |v| NonZeroU64::new(v).unwrap();
    let u = |v| NonZeroU32::new(v).unwrap();
    ValueModelLimits::new(u(64), u(64), n(4096), n(10_000))
}
fn selection() -> LiteralRuleSelection {
    LiteralRuleSelection::new(&SELECTED.map(N::Xsd))
}

async fn rdf(seed: u64) -> Verdict {
    let mut f = Fixture::new();
    let graphs = Graphs::generate(&mut f, seed);
    f.store.inner.asserted.extend(graphs.source);
    let target = MemoryStore::new(graphs.target).snapshot().await.unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    let source = config();
    let outcome = Rdf12Entailment::new(Rdf12EntailmentConfig {
        axioms: source.axioms,
        traversal: source.traversal,
        inspection: source.inspection,
        literals: source.literals,
        properties: n(3000),
        conflicts: source.conflicts,
        search: search(),
        iri_bytes: source.iri_bytes,
    })
    .with_selected(Rdf12SelectedMap::new(
        selection(),
        NumericValueLimits::new(4096, 1_000_000).unwrap(),
        n(1_000_000),
        models(),
    ))
    .run(
        &mut f.store,
        &target,
        &f.access,
        &mut Diagnostics::default(),
    )
    .await
    .unwrap();
    match outcome {
        Rdf12EntailmentOutcome::Entailed(_) => Verdict::Entailed,
        Rdf12EntailmentOutcome::NotEntailed { .. } => Verdict::NotEntailed,
        Rdf12EntailmentOutcome::Inconsistent(_) => Verdict::Inconsistent,
        Rdf12EntailmentOutcome::Unsupported { .. } => panic!("seed {seed}: {outcome:?}"),
    }
}
fn search() -> EntailmentLimits {
    let u = |v| NonZeroU32::new(v).unwrap();
    EntailmentLimits::new(u(64), u(64), u(256), NonZeroU64::new(10_000_000).unwrap())
}

async fn rdfs(seed: u64) -> (Verdict, u64) {
    let mut f = Fixture::new();
    let graphs = Graphs::generate(&mut f, seed);
    f.store.inner.asserted.extend(graphs.source);
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new(graphs.target).snapshot().await.unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    let u = |v| NonZeroU32::new(v).unwrap();
    let outcome = Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(10_000), n(100_000)),
            search(),
            u(4096),
        ),
        RunLimits::new(u(32), n(3000), n(1_000_000)),
    )
    .run_selected(
        &source,
        &mut f.store,
        &target,
        &f.access,
        selection(),
        models(),
    )
    .await
    .unwrap();
    match outcome {
        Rdfs12SchemaOutcome::Entailed(report) => (Verdict::Entailed, report.values.cases),
        Rdfs12SchemaOutcome::NotEntailed { report, .. } => {
            (Verdict::NotEntailed, report.values.cases)
        }
        Rdfs12SchemaOutcome::Inconsistent { .. } => (Verdict::Inconsistent, 0),
        Rdfs12SchemaOutcome::Unsupported { .. } => panic!("seed {seed}: {outcome:?}"),
    }
}

#[tokio::test]
async fn value_cases_agree_with_the_rdf_regime() {
    let mut by_cases = [0_u32; 2];
    let mut verdicts = [0_u32; 3];
    for seed in 1..=600 {
        let (verdict, cases) = rdfs(seed).await;
        assert_eq!(rdf(seed).await, verdict, "seed {seed}");
        verdicts[verdict as usize] += 1;
        if cases > 0 {
            by_cases[verdict as usize] += 1;
        }
    }
    println!("verdicts {verdicts:?}, decided by cases {by_cases:?}");
    // The comparison is only meaningful when every kind of verdict occurs.
    assert!(verdicts.iter().chain(&by_cases).all(|count| *count >= 10));
}
