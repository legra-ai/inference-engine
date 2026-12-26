use super::{Joins, Matches};
use crate::reasoning::{
    Inference, Limit, ReasoningError, ReasoningStore, TripleCursor, TripleSource,
    program::{Atom, Bindings, Relation, Rule, RuleReference, Slot},
};
use Slot::{Constant as C, Variable as V};
use datalog_structural_model::RuleIndex;
use std::{
    io,
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

fn rule(variables: usize, premises: &[[Slot<u64>; 3]]) -> Rule<u64> {
    let atom = |slots: &[Slot<u64>; 3]| Atom {
        relation: Relation::Triple,
        slots: slots.to_vec(),
    };
    Rule {
        given: Vec::new(),
        id: RuleReference::Program(RuleIndex::new(0)),
        head: atom(&premises[0]),
        premises: premises.iter().map(atom).collect(),
        calculations: Vec::new(),
        grouping: None,
        only_rdf: false,
        restates: false,
        negations: Vec::new(),
        creations: Vec::new(),
        variables,
    }
}
/// A path of four edges with different predicates.
fn chain() -> Rule<u64> {
    let edge = |n: usize| [V(n), C(10 + n as u64), V(n + 1)];
    rule(5, &[edge(0), edge(1), edge(2), edge(3)])
}

/// Joins read only the relation that they are given.
#[derive(Default)]
struct Control(Arc<AtomicBool>);
impl ReasoningStore for Control {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Source;
    async fn resolve_iri(&mut self, _: &str) -> io::Result<u64> {
        unreachable!("the constants of a rule are resolved")
    }
    async fn snapshot(&mut self) -> io::Result<Source> {
        unreachable!("the relation is chosen")
    }
    async fn contains(&mut self, _: &[u64; 3]) -> io::Result<bool> {
        unreachable!("a match is not stored here")
    }
    async fn insert_inferred(&mut self, _: Inference<u64>) -> io::Result<bool> {
        unreachable!("a match is not stored here")
    }
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Open,
    End,
    CancelAtEnd,
}
enum Rows {
    Few(Vec<[u64; 3]>),
    /// One edge from each number to the next, for each predicate.
    Edges(u64),
}
#[derive(Default)]
struct Counts {
    opened: AtomicUsize,
    live: AtomicUsize,
    peak: AtomicUsize,
}
struct Source {
    rows: Rows,
    fault: Fault,
    counts: Arc<Counts>,
    cancel: Arc<AtomicBool>,
}
struct Cursor {
    rows: Box<dyn Iterator<Item = [u64; 3]> + Send>,
    fault: Fault,
    counts: Arc<Counts>,
    cancel: Arc<AtomicBool>,
}
impl TripleSource for Source {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Cursor> {
        let last = pattern[1] == Some(13);
        if last && self.fault == Fault::Open {
            return Err(io::Error::other("a late probe failed to open"));
        }
        self.counts.opened.fetch_add(1, Ordering::Relaxed);
        let live = self.counts.live.fetch_add(1, Ordering::Relaxed) + 1;
        self.counts.peak.fetch_max(live, Ordering::Relaxed);
        let matching = move |row: &[u64; 3]| {
            let mut fields = pattern.iter().zip(row);
            fields.all(|(bound, term)| bound.is_none_or(|bound| bound == *term))
        };
        let rows: Box<dyn Iterator<Item = _> + Send> = match &self.rows {
            Rows::Few(rows) => Box::new(rows.clone().into_iter().filter(matching)),
            Rows::Edges(count) => {
                let predicate = pattern[1].expect("each edge has a known predicate");
                let from = pattern[0].map_or(1..=*count, |from| from..=from.min(*count));
                Box::new(from.map(move |n| [n, predicate, n + 1]).filter(matching))
            }
        };
        Ok(Cursor {
            rows,
            fault: if last { self.fault } else { Fault::None },
            counts: self.counts.clone(),
            cancel: self.cancel.clone(),
        })
    }
}
impl TripleCursor for Cursor {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        let row = self.rows.next();
        match self.fault {
            Fault::End if row.is_none() => return Err(io::Error::other("a late read failed")),
            Fault::CancelAtEnd if row.is_none() => self.cancel.store(true, Ordering::Relaxed),
            _ => {}
        }
        Ok(row)
    }
}
impl Drop for Cursor {
    fn drop(&mut self) {
        self.counts.live.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Each match: the values, and the facts that it uses.
#[derive(Default)]
struct Found(Vec<(Vec<u64>, Vec<[u64; 3]>)>);
impl Matches<Control> for Found {
    type Error = ReasoningError<io::Error>;
    async fn found(
        &mut self,
        _: &mut Control,
        rule: &Rule<u64>,
        bindings: Bindings<u64>,
    ) -> Result<(), Self::Error> {
        let evidence = rule.evidence(&bindings);
        let values = bindings.iter().map(|value| value.unwrap()).collect();
        self.0.push((values, evidence));
        Ok(())
    }
}

struct Outcome {
    found: Found,
    examined: u64,
    counts: Arc<Counts>,
    result: Result<(), ReasoningError<io::Error>>,
}
async fn apply(rule: &Rule<u64>, rows: Rows, fault: Fault, work: (u64, u64)) -> Outcome {
    let mut store = Control::default();
    apply_in(&mut store, rule, rows, fault, work).await
}
async fn apply_in(
    store: &mut Control,
    rule: &Rule<u64>,
    rows: Rows,
    fault: Fault,
    (mut examined, limit): (u64, u64),
) -> Outcome {
    let source = Source {
        rows,
        fault,
        counts: Arc::default(),
        cancel: store.0.clone(),
    };
    let mut found = Found::default();
    let mut joins = Joins {
        store,
        matches: &mut found,
        examined: &mut examined,
        limit: NonZeroU64::new(limit).unwrap(),
    };
    let result = joins.apply(rule, &source).await;
    assert_eq!(source.counts.live.load(Ordering::Relaxed), 0);
    Outcome {
        found,
        examined,
        counts: source.counts,
        result,
    }
}

#[tokio::test]
async fn a_cyclic_rule_finds_each_match_with_its_facts_in_the_order_of_the_rule() {
    let rule = rule(
        3,
        &[
            [V(0), C(10), V(1)],
            [V(1), C(11), V(2)],
            [V(2), C(12), V(0)],
        ],
    );
    let rows = vec![
        [1, 10, 2],
        [1, 10, 3],
        [2, 11, 4],
        [2, 11, 5],
        [3, 11, 6],
        [4, 12, 1],
        [5, 12, 7],
        [6, 12, 1],
    ];
    // An exact budget can still exhaust every cursor.
    let outcome = apply(&rule, Rows::Few(rows), Fault::None, (0, 7)).await;
    outcome.result.unwrap();
    assert_eq!(outcome.examined, 7);
    let mut found = outcome.found.0;
    found.sort_unstable();
    let expected = [
        (vec![1, 2, 4], vec![[1, 10, 2], [2, 11, 4], [4, 12, 1]]),
        (vec![1, 3, 6], vec![[1, 10, 3], [3, 11, 6], [6, 12, 1]]),
    ];
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_repeated_variable_rejects_rows_that_still_count_as_work() {
    let rule = rule(1, &[[V(0), C(13), V(0)]]);
    let rows = Rows::Few(vec![[8, 13, 9], [9, 13, 9]]);
    let outcome = apply(&rule, rows, Fault::None, (0, 2)).await;
    outcome.result.unwrap();
    assert_eq!(outcome.found.0, [(vec![9], vec![[9, 13, 9]])]);
    assert_eq!(outcome.examined, 2);
}

#[tokio::test]
async fn work_that_was_done_before_counts_against_the_same_limit() {
    let rule = rule(2, &[[V(0), C(10), V(1)]]);
    for before in [1, 2] {
        let rows = Rows::Few(vec![[1, 10, 2]]);
        let outcome = apply(&rule, rows, Fault::None, (before, 1)).await;
        assert!(matches!(
            outcome.result,
            Err(ReasoningError::LimitExceeded(Limit::Matches))
        ));
        assert_eq!(outcome.examined, before);
    }
}

#[tokio::test]
async fn a_large_relation_is_read_with_a_bounded_number_of_cursors() {
    // Rows that exist only when they are read; this does not measure memory.
    let limit = 100_000;
    let outcome = apply(
        &chain(),
        Rows::Edges(1_000_000_000),
        Fault::None,
        (0, limit),
    )
    .await;
    assert!(matches!(
        outcome.result,
        Err(ReasoningError::LimitExceeded(Limit::Matches))
    ));
    assert_eq!(outcome.examined, limit);
    let found = &outcome.found.0;
    assert!(
        found.len() > 10_000,
        "matches come before the end of the input"
    );
    assert_eq!(found[0].0, [1, 2, 3, 4, 5]);
    assert_eq!(found[0].1, [[1, 10, 2], [2, 11, 3], [3, 12, 4], [4, 13, 5]]);
    assert!(outcome.counts.peak.load(Ordering::Relaxed) <= 1 + 3 * (super::AHEAD + 1));
}

#[tokio::test]
async fn a_late_failure_ends_the_rule_and_drops_every_cursor() {
    for fault in [Fault::End, Fault::CancelAtEnd, Fault::Open] {
        let outcome = apply(&chain(), Rows::Edges(10), fault, (0, 100)).await;
        let error = outcome.result.unwrap_err();
        assert!(match fault {
            Fault::CancelAtEnd => matches!(error, ReasoningError::Cancelled),
            _ => matches!(error, ReasoningError::Storage(_)),
        });
    }
}

#[tokio::test]
async fn nothing_is_read_after_cancellation_and_an_empty_relation_has_no_matches() {
    for cancelled in [false, true] {
        let mut store = Control::default();
        store.0.store(cancelled, Ordering::Relaxed);
        let outcome = apply_in(&mut store, &chain(), Rows::Edges(0), Fault::None, (0, 1)).await;
        assert_eq!(outcome.result.is_err(), cancelled);
        assert!(outcome.found.0.is_empty());
        let opened = outcome.counts.opened.load(Ordering::Relaxed);
        assert_eq!((opened, outcome.examined), (usize::from(!cancelled), 0));
    }
}
