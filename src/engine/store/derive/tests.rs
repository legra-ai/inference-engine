//! Rules that are not among those of RDFS: large recursion and three premises.
use super::{
    super::{
        Budget, Env, View,
        disk::Disk,
        key::{Key, Order},
        relation::Relation,
        run::Keys,
    },
    Derivation, Event, Reading, Reservations,
    filters::Calculations,
    groups::GroupingRule,
    rule::Size,
};
use crate::engine::ScratchFiles;
use crate::{
    engine::id::{Id, TermClass},
    expressions::{Expression, Function},
    reasoning::program::{self, Atom, Calculation, Grouping, Rule, RuleReference, Slot},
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
        given: Vec::new(),
        id: RuleReference::Program(RuleIndex::new(0)),
        head,
        premises,
        calculations: Vec::new(),
        grouping: None,
        only_rdf: false,
        restates: false,
        negations: Vec::new(),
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
pub(in crate::engine::store) fn env(workers: usize, memory: Option<u64>) -> Arc<Env> {
    let budget = Budget::new(memory, NonZeroUsize::new(workers));
    let disk = Disk::new(ScratchFiles::System, u64::MAX, &budget).unwrap();
    Arc::new(Env::new(budget, disk, u64::MAX))
}
/// Rows with a large join for one round, and the rule for it.
pub(in crate::engine::store) fn chain(count: u64) -> (Vec<Key>, [Rule<Id>; 2]) {
    let rows = (0..count).flat_map(|n| [[n + 10, 1, 1 + n % 7], [1 + n % 7, 1, n + 10]]);
    let keys = rows.map(|row| Key::new(Order::Pos, row.map(id)));
    (keys.collect(), rules())
}
/// Apply rules once. Returns the new rows, and how many rows were examined for them.
async fn round(
    env: &Arc<Env>,
    rules: &[Rule<Id>],
    view: &View,
    earlier: Option<&View>,
) -> (Keys, u64) {
    let nothing = Reservations {
        hidden: Arc::new([]),
        review: None,
        reports: false,
        counts: true,
    };
    let reading = Reading::of(rules, view, earlier);
    let round = Derivation::start(env, reading, nothing).await;
    let Event::Done(found) = round.unwrap().next().await.unwrap() else {
        unreachable!("nothing is reviewed");
    };
    (found.keys, found.matches)
}
async fn add(env: &Arc<Env>, relation: &mut Relation, rows: &[Triple]) {
    let mut session = env.sort();
    let keys = rows.iter().map(|row| Key::new(Order::Pos, row.map(id)));
    session.extend(&keys.collect::<Vec<_>>()).await.unwrap();
    let keys = session.finish().await.unwrap();
    relation.push(env, keys).await.unwrap();
}
/// Apply rules until nothing is new. Returns the rows and the number of rounds.
pub(super) async fn close(
    env: &Arc<Env>,
    rows: &[Triple],
    rules: &[Rule<Id>],
) -> (Relation, usize) {
    let mut relation = Relation::default();
    add(env, &mut relation, rows).await;
    let mut earlier: Option<View> = None;
    let mut rounds = 0;
    loop {
        rounds += 1;
        let view = relation.view();
        let (keys, _) = round(env, rules, &view, earlier.as_ref()).await;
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

/// Rows in several runs, and keys to look up that are before, between and after them.
#[tokio::test]
async fn keys_without_rows_do_not_hide_those_that_have_some() {
    let follow = [rule(atom(0, 3, 2), vec![atom(0, 1, 1), atom(1, 2, 2)])];
    for (workers, memory) in [(1, None), (3, Some(1))] {
        let env = env(workers, memory);
        let mut relation = Relation::default();
        // Each asks for another key, and most have no rows.
        let asked: Vec<_> = (0..6000).map(|n| [20_000 + n, 1, 1000 + n]).collect();
        add(&env, &mut relation, &asked).await;
        let mut expected = BTreeSet::new();
        for run in 0..4 {
            let keys = (900..7100).filter(|key| key % 1709 < 3 || (key / 200) % 5 == run);
            let rows: Vec<_> = keys.map(|key| [key, 2, 40_000 + run]).collect();
            add(&env, &mut relation, &rows).await;
            let known = rows.iter().filter(|row| (1000..7000).contains(&row[0]));
            expected.extend(known.map(|row| [row[0] + 19_000, 3, row[2]]));
        }
        let (keys, _) = round(&env, &follow, &relation.view(), None).await;
        let mut found = Relation::default();
        found.push(&env, keys).await.unwrap();
        assert_eq!(rows(&mut found).await, expected);
    }
}
/// A filter that needs nothing calculated comes first, so that a match which goes calculates
/// nothing.
#[test]
fn a_filter_comes_before_a_value_that_it_does_not_need() {
    let size = Size::of(1);
    let mut rule = rule(atom(0, 9, 2), vec![atom(0, 1, 1), atom(2, 2, 3)]);
    let is_literal = |variable| {
        let variable = Expression::Operand(Slot::Variable(variable));
        Calculation::Keep(Expression::Call(Function::IsLiteral, vec![variable]))
    };
    let value = Expression::Operand(Slot::Variable(1));
    rule.calculations = vec![
        Calculation::Meet(Slot::Variable(3), value.clone()),
        is_literal(3),
        is_literal(1),
    ];
    let steps = rule.steps(0, &[size; 2]);
    let calculations = Calculations::new(rule.calculations.clone(), &steps, rule.variables);
    let ordered = [is_literal(1), Calculation::Set(3, value), is_literal(3)];
    assert_eq!(calculations.after(1), ordered);
    assert!(calculations.last.is_empty());
}

/// `x 1 c, c 9 d → x 1 d`: property 1 gives the class, and 9 is an equivalence.
fn equivalence() -> Rule<Id> {
    rule(atom(0, 1, 2), vec![atom(1, 9, 2), atom(0, 1, 1)])
}
#[tokio::test]
async fn a_rule_that_cannot_match_reads_nothing_until_it_can() {
    let env = env(1, None);
    let mut relation = Relation::default();
    let mut members: Vec<Triple> = (0..10_000).map(|n| [1000 + n, 1, 5]).collect();
    // Rows on both sides of the missing premise, in the same block.
    members.extend([[5, 8, 6], [5, 10, 6]]);
    add(&env, &mut relation, &members).await;
    let rules = [equivalence()];
    let first = relation.view();
    let (new, examined) = round(&env, &rules, &first, None).await;
    assert_eq!((new.rows(), examined), (0, 0));
    // The premise appears in the second round, and the members are old by then.
    add(&env, &mut relation, &[[5, 9, 6]]).await;
    let (new, _) = round(&env, &rules, &relation.view(), Some(&first)).await;
    assert_eq!(new.rows(), 10_000);
}
#[tokio::test]
async fn a_reflexive_row_does_not_read_every_fact_again() {
    let env = env(1, None);
    let mut relation = Relation::default();
    let mut members: Vec<Triple> = (0..10_000).map(|n| [1000 + n, 1, 5]).collect();
    members.push([5, 9, 5]);
    add(&env, &mut relation, &members).await;
    let rules = [equivalence()];
    let first = relation.view();
    let (new, examined) = round(&env, &rules, &first, None).await;
    assert_eq!((new.rows(), examined), (0, 1));
    // Another row for the same class still reads all of them.
    add(&env, &mut relation, &[[5, 9, 6]]).await;
    let (new, _) = round(&env, &rules, &relation.view(), Some(&first)).await;
    assert_eq!(new.rows(), 10_000);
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
/// Rules of one relation put their matches into the same groups, which are made once.
#[test]
fn rules_of_one_relation_have_one_grouping() {
    let of = |relation: usize, property: u64| {
        let mut head = atom(0, 1, 1);
        head.relation = program::Relation::Group(relation);
        let grouping = Grouping {
            keys: vec![0],
            solution: vec![1],
            aggregates: Vec::new(),
            is_always_there: false,
            watched: None,
        };
        Rule {
            grouping: Some(grouping),
            ..rule(head, vec![atom(0, property, 1)])
        }
    };
    let [first, _] = rules();
    let each = GroupingRule::each(&[of(7, 1), first, of(8, 2), of(7, 3)]);
    let relations: Vec<_> = each.iter().map(|one| one.relation).collect();
    assert_eq!(relations, [7, 8]);
}
