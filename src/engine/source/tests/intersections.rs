//! Many intersections in one round, for the members that a plain evaluation finds.
use super::*;
use crate::reasoning::Kept;
use rdf_reasoning::OwlListRuleId;
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};

struct Numbers(u64);
impl Numbers {
    fn below(&mut self, limit: u64) -> u64 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % limit
    }
}
/// Things and classes by number, with the class second.
type Members = BTreeSet<[usize; 2]>;

/// The members of the intersections. A list is a class and the classes of its members.
fn plain(members: &Members, lists: &[(usize, Vec<usize>)], things: usize) -> Members {
    let of = |(class, list): &(usize, Vec<usize>)| {
        let is_member =
            |thing: &usize| list.iter().all(|class| members.contains(&[*thing, *class]));
        let class = *class;
        let all: Vec<_> = (0..things).filter(is_member).collect();
        all.into_iter().map(move |thing| [thing, class])
    };
    lists.iter().flat_map(of).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn intersections_have_the_members_of_a_plain_evaluation() {
    const THINGS: usize = 1200;
    const CLASSES: usize = 30;
    for (seed, workers, memory) in [(1, 1, None), (2, 5, None), (3, 2, Some(1 << 20))] {
        let fixture = Fixture::new(Settings {
            workers: NonZeroUsize::new(workers),
            memory,
            ..Settings::default()
        });
        let work = Arc::new(Work::new(u64::MAX));
        let graph = fixture.storage.empty_graph();
        let mut store = Store::new(fixture.storage.clone(), graph, work);
        let rdf_type = store.resolve_iri(TYPE).await.unwrap();
        let mut things = Vec::new();
        for thing in 0..THINGS {
            things.push(store.resolve_iri(&format!("urn:x{thing}")).await.unwrap());
        }
        let numbered: BTreeMap<_, _> = things.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut classes = Vec::new();
        for class in 0..CLASSES + 60 {
            classes.push(store.resolve_iri(&format!("urn:c{class}")).await.unwrap());
        }
        let mut numbers = Numbers(seed);
        let mut below = |limit: usize| numbers.below(limit as u64) as usize;
        // Each step adds a run. The last ones only have rows of some classes.
        let mut members = Members::new();
        let mut views = Vec::new();
        for step in [CLASSES, CLASSES, 5, 3] {
            for (class, class_id) in classes.iter().enumerate().take(step) {
                for (thing, id) in things.iter().enumerate() {
                    let is_new = below((1 + class % 9) * 2) == 0;
                    if is_new && members.insert([thing, class]) {
                        store.graph.offer([*id, rdf_type, *class_id]).await.unwrap();
                    }
                }
            }
            views.push((store.snapshot().await.unwrap(), members.clone()));
        }
        let mut lists = Vec::new();
        let mut kept = Kept::new();
        for number in 0..60 {
            let length = 1 + below(if number % 8 == 0 { 20 } else { 4 });
            let of: Vec<_> = (0..length).map(|_| below(CLASSES)).collect();
            let axiom = [classes[CLASSES + number], rdf_type, rdf_type];
            let ids: Vec<_> = of.iter().map(|class| classes[*class]).collect();
            kept.add::<io::Error>(&[OwlListRuleId::ClsInt1], &axiom, &ids)
                .unwrap();
            lists.push((CLASSES + number, of));
        }
        // The rules must not read these, and the last view has them.
        let hidden: Vec<_> = members.iter().step_by(997).copied().collect();
        let triple = |[thing, class]: [usize; 2]| [things[thing], rdf_type, classes[class]];
        let visible = |members: &Members| {
            let mut members = members.clone();
            members.retain(|row| !hidden.contains(row));
            members
        };
        let all = plain(&visible(&members), &lists, THINGS);
        let (view, _) = views.last().unwrap();
        for before in [Some(2), Some(0), None] {
            let known = before.map(|place: usize| &views[place]);
            let round = ListRound {
                lists: &kept,
                rdf_type,
                view,
                earlier: known.map(|(view, _)| view),
                hidden: hidden.iter().map(|row| triple(*row)).collect(),
                review: None,
            };
            assert_eq!(store.begin_lists(round).await.unwrap(), Some(Vec::new()));
            let done = store.next_step().await.unwrap();
            assert!(matches!(done, RoundStep::Done { matches: 1.. }));
            // What follows from the earlier view alone was derived before, so it can be left out.
            let old = known.map(|(_, old)| plain(&visible(old), &lists, THINGS));
            let old = old.unwrap_or_default();
            // bounded: the members in this test.
            let mut found = Members::new();
            let after = store.snapshot().await.unwrap();
            for (class, class_id) in classes.iter().enumerate().skip(CLASSES) {
                let pattern = [None, Some(rdf_type), Some(*class_id)];
                let mut rows = after.scan(pattern).await.unwrap();
                while let Some([thing, ..]) = rows.next().await.unwrap() {
                    found.insert([numbered[&thing], class]);
                }
            }
            assert!(found.is_subset(&all), "a wrong member, seed {seed}");
            let needed: Members = all.difference(&old).copied().collect();
            assert!(needed.is_subset(&found), "a missing member, seed {seed}");
        }
        assert!(all.len() > THINGS);
    }
}
