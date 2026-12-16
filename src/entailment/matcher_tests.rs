//! Capped two-row fixtures exercise value aliases and one global target binding.
use super::*;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
};

struct Graph(Vec<[u64; 3]>);
struct Cursor(std::vec::IntoIter<[u64; 3]>);
impl TripleCursor for Cursor {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        Ok(self.0.next())
    }
}
impl TripleSource for Graph {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, probe: [Option<u64>; 3]) -> io::Result<Cursor> {
        Ok(Cursor(
            self.0
                .iter()
                .filter(|row| {
                    row.iter()
                        .zip(&probe)
                        .all(|(a, b)| b.is_none_or(|b| *a == b))
                })
                .copied()
                .collect::<Vec<_>>()
                .into_iter(),
        ))
    }
}
struct Terms;
impl EntailmentTerms for Terms {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, t: &u64) -> io::Result<bool> {
        Ok(*t == 100)
    }
    async fn triple_term(&self, _: &u64) -> io::Result<Option<[u64; 3]>> {
        Ok(None)
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}
struct Aliases {
    fail: bool,
}
impl MatchingEquality<u64, io::Error> for Aliases {
    fn identity_probes(&self) -> bool {
        false
    }
    async fn equivalent(&mut self, a: &u64, b: &u64, _: u64) -> io::Result<EqualityResult> {
        if self.fail {
            return Err(io::Error::other("native comparison failed"));
        }
        Ok(EqualityResult {
            same: a == b || matches!((*a, *b), (10, 11) | (11, 10)),
            steps: 0,
        })
    }
}
fn engine() -> SimpleEntailment {
    SimpleEntailment::new(EntailmentLimits::new(
        NonZeroU32::new(8).unwrap(),
        NonZeroU32::new(8).unwrap(),
        NonZeroU32::new(8).unwrap(),
        NonZeroU64::new(1000).unwrap(),
    ))
}
async fn matches(source: Vec<[u64; 3]>, goal: Vec<[u64; 3]>) -> bool {
    engine()
        .check_equivalent(
            &Graph(source),
            &Graph(goal),
            &Terms,
            &mut Aliases { fail: false },
        )
        .await
        .unwrap()
        .entailed
}
#[tokio::test]
async fn declared_aliases_do_not_use_incomplete_identity_probes() {
    assert!(matches(vec![[1, 2, 10]], vec![[1, 2, 11]]).await);
    assert!(!matches(vec![[1, 2, 10]], vec![[1, 2, 12]]).await);
    assert!(
        !engine()
            .check(&Graph(vec![[1, 2, 10]]), &Graph(vec![[1, 2, 11]]), &Terms)
            .await
            .unwrap()
            .entailed
    );
}
#[tokio::test]
async fn one_blank_binding_accepts_aliases_but_rejects_distinct_values() {
    assert!(matches(vec![[1, 2, 10], [3, 2, 11]], vec![[1, 2, 100], [3, 2, 100]]).await);
    assert!(!matches(vec![[1, 2, 10], [3, 2, 12]], vec![[1, 2, 100], [3, 2, 100]]).await);
}
#[tokio::test]
async fn native_comparison_errors_abort_matching() {
    assert!(matches!(
        engine()
            .check_equivalent(
                &Graph(vec![[1, 2, 10]]),
                &Graph(vec![[1, 2, 11]]),
                &Terms,
                &mut Aliases { fail: true }
            )
            .await,
        Err(EntailmentError::Storage(_))
    ));
}
