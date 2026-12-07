//! Extensional class inclusion does not force an intensional subclass relation.
#[allow(dead_code)]
mod declaration_support;
#[allow(dead_code)]
mod source_support;
use declaration_support::checker;
use inference_engine::{
    entailment::{Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaOutcome, Rdfs12SchemaRefutation},
    reasoning::{LiteralRole, ReasoningStore, TermPosition},
};
use source_support::{Fixture, MemoryStore};

struct Classes {
    f: Fixture,
    x: u64,
    y: u64,
    class: u64,
}
impl Classes {
    fn new() -> Self {
        let mut f = Fixture::new();
        let x = f.iri("urn:subclass:X");
        let y = f.iri("urn:subclass:Y");
        let class = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
        let domain = f.iri("http://www.w3.org/2000/01/rdf-schema#domain");
        f.store
            .inner
            .asserted
            .extend([[x, 1, class], [1, domain, y]]);
        Self { f, x, y, class }
    }
    async fn decide(&mut self, goal: [u64; 3]) -> Rdfs12SchemaOutcome<u64> {
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        checker(100000)
            .run(&source, &mut self.f.store, &target, &self.f.access)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_domain_for_rdf_type_does_not_assert_the_class_inclusion_as_subclass() {
    let mut d = Classes::new();
    let source = d.f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker(100000)
            .check_consistency(&source, &d.f.access)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    let goal = [d.x, 2, d.y];
    let outcome = d.decide(goal).await;
    let Rdfs12SchemaOutcome::NotEntailed {
        report,
        refutation: Rdfs12SchemaRefutation::AbsentSubclassPath { occurrence },
    } = &outcome
    else {
        panic!("expected intensional subclass countermodel: {outcome:?}")
    };
    assert!(report.matching.entailed);
    assert!(report.search_steps > report.matching.steps);
    assert_eq!(occurrence.root, goal);
    assert_eq!(occurrence.term, 2);
    assert_eq!(occurrence.role, LiteralRole::TargetContext);
    assert!(occurrence.path.positions().eq([&TermPosition::Predicate]));
    assert!(d.f.store.inner.inferred.contains(&[d.x, 1, d.y]));
    assert!(!d.f.store.inner.inferred.contains(&goal));
    assert_eq!(
        serde_json::from_str::<Rdfs12SchemaOutcome<u64>>(&serde_json::to_string(&outcome).unwrap())
            .unwrap(),
        outcome
    );
    assert_eq!(
        postcard::from_bytes::<Rdfs12SchemaOutcome<u64>>(&postcard::to_allocvec(&outcome).unwrap())
            .unwrap(),
        outcome
    );
}

#[tokio::test]
async fn distinct_ordinary_classes_can_have_equal_extensions_without_a_subclass_edge() {
    let mut d = Classes::new();
    d.f.store.inner.asserted.clear();
    d.f.store.inner.asserted.insert([d.x, 1, d.class]);
    assert!(matches!(
        d.decide([d.x, 2, d.y]).await,
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}

#[tokio::test]
async fn a_transitive_subclass_path_is_never_refuted_from_raw_source_absence() {
    let mut d = Classes::new();
    let middle = d.f.iri("urn:subclass:middle");
    d.f.store.inner.asserted.clear();
    d.f.store
        .inner
        .asserted
        .extend([[d.x, 2, middle], [middle, 2, d.y]]);
    assert!(!d.f.store.inner.asserted.contains(&[d.x, 2, d.y]));
    assert!(matches!(
        d.decide([d.x, 2, d.y]).await,
        Rdfs12SchemaOutcome::Unsupported { .. }
    ));
    assert!(d.f.store.inner.inferred.contains(&[d.x, 2, d.y]));
}

#[tokio::test]
async fn absent_reflexive_pair_in_core_does_not_falsify_the_universal_class_model() {
    let mut d = Classes::new();
    d.f.store.inner.asserted.clear();
    assert!(matches!(
        d.decide([d.x, 2, d.x]).await,
        Rdfs12SchemaOutcome::Unsupported { .. }
    ));
    assert!(!d.f.store.inner.inferred.contains(&[d.x, 2, d.x]));
}
