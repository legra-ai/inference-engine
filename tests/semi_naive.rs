//! Reading only added tuples must find what reading every tuple again finds.

mod support;
use inference_engine::reasoning::{Evidence, ExecutionProfile, Reasoner, RunReport};
use std::collections::BTreeSet;
use support::{SUBCLASS, Store, TYPE, limits};

/// A small deterministic number source; the seed names the case that failed.
struct Numbers(u64);
impl Numbers {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % end
    }
}

fn schema(store: &mut Store, local: &str) -> u64 {
    store.iri(&format!("http://www.w3.org/2000/01/rdf-schema#{local}"))
}

/// A graph in which schema terms are also ordinary subjects and objects.
fn graph(seed: u64) -> Store {
    let mut numbers = Numbers(seed);
    let mut store = Store::default();
    let subproperty = schema(&mut store, "subPropertyOf");
    let vocabulary = [
        TYPE,
        SUBCLASS,
        subproperty,
        schema(&mut store, "domain"),
        schema(&mut store, "range"),
        schema(&mut store, "Class"),
        schema(&mut store, "Datatype"),
        schema(&mut store, "ContainerMembershipProperty"),
    ];
    for _ in 0..6 + numbers.below(14) {
        let predicate = match numbers.below(10) {
            0..6 => vocabulary[numbers.below(5) as usize],
            _ => 10 + numbers.below(4),
        };
        let mut term = || match numbers.below(8) {
            0 => vocabulary[numbers.below(8) as usize],
            _ => 10 + numbers.below(9),
        };
        store.asserted.insert([term(), predicate, term()]);
    }
    store
}

async fn close(store: &mut Store, profile: ExecutionProfile) -> RunReport {
    Reasoner::new(profile, limits(4096, 64, 10_000_000))
        .run(store)
        .await
        .unwrap()
}

/// Every proof must use only tuples that were known before its conclusion.
fn assert_founded(store: &Store) {
    let mut known: BTreeSet<_> = store.asserted.clone();
    for inference in &store.evidence {
        let Evidence::Rule { premises, .. } = &inference.evidence else {
            panic!("a rule run records rule evidence");
        };
        assert!(premises.iter().all(|premise| known.contains(premise)));
        assert!(known.insert(inference.triple));
    }
}

#[tokio::test]
async fn added_tuples_are_enough_to_reach_the_same_fixpoint() {
    let mut rounds = 0;
    for seed in 0..300 {
        for profile in [ExecutionProfile::RdfsCore, ExecutionProfile::RdfsSubclass] {
            let mut every = graph(seed);
            every.hide_additions = true;
            let mut added = graph(seed);
            let all = close(&mut every, profile).await;
            let new = close(&mut added, profile).await;
            assert_eq!(every.inferred, added.inferred, "seed {seed}");
            assert_eq!(
                (all.rounds, all.inferred),
                (new.rounds, new.inferred),
                "seed {seed}"
            );
            assert!(new.matches <= all.matches, "seed {seed}");
            assert_founded(&added);
            rounds = rounds.max(new.rounds);
        }
    }
    assert!(rounds > 3, "the cases must need several rounds");
}

#[tokio::test]
async fn a_long_chain_does_not_read_old_tuples_in_every_round() {
    // bounded: 40 links, which close to 780 tuples.
    let chain = || Store::new((10..50).map(|class| [class, SUBCLASS, class + 1]));
    let mut every = chain();
    every.hide_additions = true;
    let mut added = chain();
    let all = close(&mut every, ExecutionProfile::RdfsSubclass).await;
    let new = close(&mut added, ExecutionProfile::RdfsSubclass).await;
    assert_eq!(every.inferred, added.inferred);
    assert_eq!(added.inferred.len(), 780);
    assert!(
        new.matches * 2 < all.matches,
        "{} of {} matches",
        new.matches,
        all.matches
    );
}
