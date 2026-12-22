//! Rules that are not among those of RDFS: large recursion and three premises.
use super::{
    super::{
        Budget, Env, View,
        disk::Disk,
        key::{Key, Order},
        relation::Relation,
    },
    Derivation, Event, Reservations,
};
use crate::{
    cli::id::{Id, TermClass},
    reasoning::program::{self, Atom, Rule, RuleReference, Slot},
};
use datalog_structural_model::RuleIndex;
use std::{collections::BTreeSet, num::NonZeroUsize, sync::Arc, time::Instant};

type Triple = [u64; 3];

fn id(number: u64) -> Id {
    Id::new(number, TermClass::Iri).unwrap()
}
pub(super) fn atom(s: usize, p: u64, o: usize) -> Atom<Id> {
    Atom {
        relation: program::Relation::Triple,
        slots: vec![Slot::Variable(s), Slot::Constant(id(p)), Slot::Variable(o)],
    }
}
pub(super) fn rule(head: Atom<Id>, premises: Vec<Atom<Id>>) -> Rule<Id> {
    Rule {
        id: RuleReference::Program(RuleIndex::new(0)),
        head,
        premises,
        creations: Vec::new(),
        variables: 4,
    }
}
/// Property 1 is transitive, and a path over properties 1, 2 and 3 gives a 4.
fn rules() -> [Rule<Id>; 2] {
    let path = vec![atom(0, 1, 1), atom(1, 2, 2), atom(2, 3, 3)];
    [
        rule(atom(0, 1, 2), vec![atom(0, 1, 1), atom(1, 1, 2)]),
        rule(atom(0, 4, 3), path),
    ]
}
pub(super) fn env(workers: usize, memory: Option<u64>) -> Arc<Env> {
    let budget = Budget::new(memory, NonZeroUsize::new(workers));
    let disk = Disk::new(None, u64::MAX, &budget).unwrap();
    Arc::new(Env::new(budget, disk))
}
/// Rows with a large join for one round, and the rule for it.
pub(in crate::cli::store) fn chain(count: u64) -> (Vec<Key>, [Rule<Id>; 2]) {
    let rows = (0..count).flat_map(|n| [[n + 10, 1, 1 + n % 7], [1 + n % 7, 1, n + 10]]);
    let keys = rows.map(|row| Key::new(Order::Pos, row.map(id)));
    (keys.collect(), rules())
}
/// Apply rules until nothing is new. Returns the rows and the number of rounds.
pub(super) async fn close(
    env: &Arc<Env>,
    rows: &[Triple],
    rules: &[Rule<Id>],
) -> (Relation, usize) {
    let mut relation = Relation::default();
    let mut session = env.sort();
    let keys = rows.iter().map(|row| Key::new(Order::Pos, row.map(id)));
    session.extend(&keys.collect::<Vec<_>>()).await.unwrap();
    let keys = session.finish().await.unwrap();
    relation.push(env, keys).await.unwrap();
    let mut earlier: Option<View> = None;
    let mut rounds = 0;
    loop {
        rounds += 1;
        let view = relation.view();
        let nothing = Reservations {
            hidden: Arc::new([]),
            review: None,
        };
        let mut round = Derivation::start(env, rules, &view, earlier.as_ref(), nothing);
        let Event::Done(keys, _) = round.next().await.unwrap() else {
            unreachable!("nothing is reviewed");
        };
        if keys.is_empty() {
            return (relation, rounds);
        }
        relation.push(env, keys).await.unwrap();
        earlier = Some(view);
    }
}
async fn rows(relation: &mut Relation) -> BTreeSet<Triple> {
    let mut all = BTreeSet::new();
    for run in relation.view().runs() {
        let mut cursor = run.keys.cursor();
        while let Some(keys) = cursor.next().await.unwrap() {
            for key in keys {
                let row = key.triple(Order::Pos).map(Id::ordinal);
                assert!(all.insert(row), "a row is in two runs");
            }
        }
    }
    all
}
/// The same result, computed in the plainest way.
fn reference(edges: &[Triple]) -> BTreeSet<Triple> {
    let mut all: BTreeSet<_> = edges.iter().copied().collect();
    loop {
        let from = |node: u64, p: u64| all.iter().filter(move |row| row[0] == node && row[1] == p);
        let mut new = Vec::new();
        for [a, _, b] in all.iter().filter(|row| row[1] == 1) {
            new.extend(from(*b, 1).map(|row| [*a, 1, row[2]]));
            for [_, _, c] in from(*b, 2) {
                new.extend(from(*c, 3).map(|row| [*a, 4, row[2]]));
            }
        }
        let before = all.len();
        all.extend(new);
        if all.len() == before {
            return all;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn recursion_and_three_premises_match_a_plain_evaluation() {
    let mut edges = Vec::new();
    for n in 10..50 {
        edges.push([n, 1, n + 1]);
        edges.push([n, 1, 10 + n * 7 % 40]);
        edges.push([n, 2, 100 + n % 7]);
        edges.push([100 + n % 7, 3, 200 + n % 11]);
    }
    let expected = reference(&edges);
    assert!(expected.iter().any(|row| row[1] == 4));
    // With next to no memory, all runs go to disk.
    for (workers, memory) in [(1, None), (4, None), (2, Some(1))] {
        let env = env(workers, memory);
        let (mut relation, _) = close(&env, &edges, &rules()).await;
        assert_eq!(rows(&mut relation).await, expected);
        assert_eq!(env.disk.peak() > 0, memory.is_some());
    }
}

/// Run with `cargo test --release closure_speed -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn closure_speed() {
    let chain: Vec<_> = (10..810).map(|n| [n, 1, n + 1]).collect();
    let mut joined = Vec::new();
    for n in 0..300_000 {
        joined.push([10_000 + n, 1, 1_000_000 + n % 50_000]);
        joined.push([1_000_000 + n % 50_000, 2, 2_000_000 + n % 9_000]);
        joined.push([2_000_000 + n % 9_000, 3, 3_000_000 + n % 4_000]);
    }
    for (name, data, rule) in [("closure", &chain, 0), ("three premises", &joined, 1)] {
        for (workers, memory) in [(1, None), (8, None), (2, Some(84 << 20))] {
            let env = env(workers, memory);
            let started = Instant::now();
            let (relation, rounds) = close(&env, data, &rules()[rule..=rule]).await;
            println!(
                "{name}: {workers} workers, memory {memory:?}: {} rows, {rounds} rounds, \
                 {:.2} s, held peak {} KiB, scratch peak {} KiB",
                relation.rows(),
                started.elapsed().as_secs_f64(),
                env.budget.peak() >> 10,
                env.disk.peak() >> 10,
            );
        }
    }
}
