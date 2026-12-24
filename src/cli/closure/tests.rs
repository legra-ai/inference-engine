//! What the closure passes on to the scratch store.
use super::*;
use crate::{
    cli::{outputs::Outputs, work::Work},
    reasoning::{EqualityVocabulary, Kept, PairNames},
};
use clap::Parser;
use rdf_reasoning::OwlListRuleId;

/// This store wraps another one, and the defaults of the trait are slow and silent.
#[tokio::test]
async fn the_scratch_store_does_everything_in_bulk() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("out.nq");
    let args = ["inference-engine", "-o", output.to_str().unwrap()];
    let args = Args::parse_from(args.iter().chain(&["--rules", "rdfs,owl-equality"]));
    let (outputs, storage) = Outputs::open(&args).unwrap();
    let graph = storage.empty_graph();
    let mut store = ClosureStore {
        store: Store::new(storage.clone(), graph, Arc::new(Work::new(100_000))),
        empty: None,
        blanks: BTreeMap::new(),
    };
    let view = store.snapshot().await.unwrap();
    let equality = EqualityRound {
        vocabulary: EqualityVocabulary::resolve(&mut store, true).await.unwrap(),
        earlier: None,
        review: None,
    };
    assert!(store.begin_equality(equality).await.unwrap());
    let done = store.next_step().await.unwrap();
    assert!(matches!(done, RoundStep::Done { .. }));

    let round = RuleRound {
        rules: &[],
        view: &view,
        earlier: None,
        hidden: Arc::new([]),
        review: None,
        reports: false,
    };
    assert!(store.begin_round(round).await.unwrap());
    let done = store.next_step().await.unwrap();
    assert!(matches!(done, RoundStep::Done { .. }));

    let names = PairNames::resolve(&mut store).await.unwrap();
    let pairs = PairRound {
        view: &view,
        names: &names,
        rules: &[],
        hidden: Arc::new([]),
    };
    assert!(store.begin_pairs(pairs).await.unwrap());
    let done = store.next_step().await.unwrap();
    assert!(matches!(done, RoundStep::Done { .. }));

    let mut lists = Kept::new();
    let class = store.resolve_iri("urn:c").await.unwrap();
    for clause in [OwlListRuleId::PrpSpo2, OwlListRuleId::ClsInt1] {
        let added = lists.add::<io::Error>(&[clause], &[class; 3], &[class]);
        added.unwrap();
    }
    let round = ListRound {
        lists: &lists,
        rdf_type: class,
        view: &view,
        earlier: None,
        hidden: Arc::new([]),
        review: None,
    };
    // Only the chain needs a rule.
    assert_eq!(store.begin_lists(round).await.unwrap(), Some(vec![0]));
    let done = store.next_step().await.unwrap();
    assert!(matches!(done, RoundStep::Done { .. }));

    drop((view, store, storage));
    outputs.join().unwrap();
}
