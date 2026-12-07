use crate::source_support::{self, Fixture, MemoryStore};
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12SchemaEntailment, Rdfs12SchemaOutcome,
    },
    reasoning::{ReasoningStore, RunLimits},
};
use std::num::{NonZeroU32, NonZeroU64};

pub fn limits(steps: u64) -> Rdfs12FragmentLimits {
    let u = |v| NonZeroU32::new(v).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    let config = source_support::config();
    Rdfs12FragmentLimits::new(
        config.traversal,
        EntailmentLimits::new(u(32), u(32), u(128), n(steps)),
        config.iri_bytes,
    )
}
pub fn checker(steps: u64) -> Rdfs12SchemaEntailment {
    Rdfs12SchemaEntailment::new(
        limits(steps),
        RunLimits::new(
            NonZeroU32::new(32).unwrap(),
            NonZeroU64::new(3000).unwrap(),
            NonZeroU64::new(1000000).unwrap(),
        ),
    )
}
pub struct Declarations {
    pub f: Fixture,
    pub p: u64,
    pub a: u64,
    pub b: u64,
    pub relation: u64,
    pub class: u64,
    pub legacy_property: u64,
}
impl Declarations {
    pub fn new(relation: &str) -> Self {
        let mut f = Fixture::new();
        let p = f.iri("urn:declaration:p");
        let a = f.iri("urn:declaration:A");
        let b = f.iri("urn:declaration:B");
        let relation = f.iri(&format!("http://www.w3.org/2000/01/rdf-schema#{relation}"));
        let class = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
        let legacy_property = f.iri("http://www.w3.org/2000/01/rdf-schema#Property");
        f.store.inner.asserted.extend([
            [a, 1, class],
            [a, 2, b],
            [b, 1, class],
            [p, 1, legacy_property],
            [p, relation, a],
        ]);
        Self {
            f,
            p,
            a,
            b,
            relation,
            class,
            legacy_property,
        }
    }
    pub async fn decide(
        &mut self,
        rows: impl IntoIterator<Item = [u64; 3]>,
    ) -> Rdfs12SchemaOutcome<u64> {
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new(rows).snapshot().await.unwrap();
        checker(100000)
            .run(&source, &mut self.f.store, &target, &self.f.access)
            .await
            .unwrap()
    }
}
