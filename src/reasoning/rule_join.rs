//! Evaluation of one rule with one body atom read from a chosen relation.
use super::{
    Evidence, Inference, Limit, Premises, ReasoningError, ReasoningStore, Staging, TripleCursor,
    TripleSource,
    plan::{Bindings, Body, Clause, Pattern},
};
use crate::lookahead::{AHEAD, Lookahead};
use std::num::NonZeroU64;

/// Rows of the first relation that share one probe of the second.
const GROUP_ROWS: usize = 256;
/// Rows of the first relation held at the same time, over all groups.
const HELD_ROWS: usize = 4096;

/// Which body atom reads the rows that drive the join, and what the other reads.
pub(super) struct Drive<'a, P> {
    /// Position of the driving atom in the shared rule definition.
    pub atom: usize,
    /// The relation of the other atom, in a rule with two.
    pub other: &'a P,
}

/// Rows of one snapshot of the store.
type Rows<S> = <<S as ReasoningStore>::Snapshot as TripleSource>::Cursor;

pub(super) fn unbound<T>() -> Bindings<T> {
    std::array::from_fn(|_| None)
}

/// Consecutive driving rows whose bindings give the other atom the same probe.
struct Group<T> {
    probe: [Option<T>; 3],
    // bounded: GROUP_ROWS rows with their fixed-size bindings.
    rows: Vec<([T; 3], Bindings<T>)>,
}

/// Applies one rule and stages what it derives.
///
/// Each distinct probe of the second relation is made once for a group of
/// driving rows, and the next few probes start while the current one is read.
/// Both only save time: rows can come in any order.
pub(super) struct RuleJoin<'a, S: ReasoningStore> {
    pub clause: &'a Clause<S::Term>,
    pub store: &'a mut S,
    pub staging: &'a mut Staging,
    pub examined: &'a mut u64,
    pub limit: NonZeroU64,
}
impl<S: ReasoningStore> RuleJoin<'_, S> {
    /// Read `rows` as the driving atom and join them with the other atom.
    pub async fn run(
        &mut self,
        drive: Drive<'_, S::Snapshot>,
        rows: Rows<S>,
    ) -> Result<(), ReasoningError<S::Error>> {
        let clause = self.clause;
        match &clause.body {
            Body::One(pattern) => self.single(pattern, rows).await,
            Body::Two(patterns) => {
                let [driving, other] = match drive.atom {
                    0 => [&patterns[0], &patterns[1]],
                    _ => [&patterns[1], &patterns[0]],
                };
                self.pairs([driving, other], &drive, rows).await
            }
        }
    }

    async fn single(
        &mut self,
        pattern: &Pattern<S::Term>,
        mut rows: Rows<S>,
    ) -> Result<(), ReasoningError<S::Error>> {
        while let Some(row) = self.read(&mut rows, pattern, &unbound()).await? {
            if let Some(bindings) = pattern.bind(&row, unbound()) {
                self.derive(&bindings, Premises::One(row)).await?;
            }
        }
        Ok(())
    }

    async fn pairs(
        &mut self,
        [driving, other]: [&Pattern<S::Term>; 2],
        drive: &Drive<'_, S::Snapshot>,
        mut rows: Rows<S>,
    ) -> Result<(), ReasoningError<S::Error>> {
        // bounded: AHEAD groups that hold HELD_ROWS rows together.
        let mut groups = std::collections::VecDeque::<Group<S::Term>>::new();
        let mut probes = Lookahead::new();
        let mut held = 0;
        // How reading ahead ended, reported after the rows read before it.
        let mut end = None;
        loop {
            while end.is_none() && probes.len() < AHEAD && held < HELD_ROWS {
                let row = match self.read(&mut rows, driving, &unbound()).await {
                    Ok(Some(row)) => row,
                    Ok(None) => {
                        end = Some(Ok(()));
                        break;
                    }
                    Err(error) => {
                        end = Some(Err(error));
                        break;
                    }
                };
                let Some(bindings) = driving.bind(&row, unbound()) else {
                    continue;
                };
                let probe = other.probe(&bindings);
                held += 1;
                match groups.back_mut() {
                    Some(group) if group.probe == probe && group.rows.len() < GROUP_ROWS => {
                        group.rows.push((row, bindings));
                    }
                    _ => {
                        probes.start(drive.other.scan(probe.clone())).await;
                        groups.push_back(Group {
                            probe,
                            rows: vec![(row, bindings)],
                        });
                    }
                }
            }
            let (Some(group), Some(probe)) = (groups.pop_front(), probes.next().await) else {
                return end.unwrap_or(Ok(()));
            };
            held -= group.rows.len();
            let mut matches = probe.map_err(ReasoningError::Storage)?;
            // All rows of the group have the same values in the probed fields.
            let [(_, shared), ..] = group.rows.as_slice() else {
                unreachable!("a group starts with a row");
            };
            while let Some(row) = self.read(&mut matches, other, shared).await? {
                for (index, (first, bindings)) in group.rows.iter().enumerate() {
                    if index > 0 {
                        self.examine().await?;
                    }
                    let Some(bindings) = other.bind(&row, bindings.clone()) else {
                        continue;
                    };
                    let premises = match drive.atom {
                        0 => [first.clone(), row.clone()],
                        _ => [row.clone(), first.clone()],
                    };
                    self.derive(&bindings, Premises::Two(premises)).await?;
                }
            }
        }
    }

    async fn read(
        &mut self,
        rows: &mut Rows<S>,
        pattern: &Pattern<S::Term>,
        bindings: &Bindings<S::Term>,
    ) -> Result<Option<[S::Term; 3]>, ReasoningError<S::Error>> {
        self.cancel()?;
        let row = rows.next().await.map_err(ReasoningError::Storage)?;
        self.cancel()?;
        let Some(row) = row else {
            return Ok(None);
        };
        self.examine().await?;
        if pattern
            .probe(bindings)
            .iter()
            .zip(&row)
            .any(|(bound, term)| bound.as_ref().is_some_and(|bound| bound != term))
        {
            return Err(ReasoningError::InvalidProbe);
        }
        Ok(Some(row))
    }
    async fn examine(&mut self) -> Result<(), ReasoningError<S::Error>> {
        if *self.examined >= self.limit.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Matches));
        }
        *self.examined += 1;
        crate::cooperative::checkpoint(*self.examined).await;
        self.cancel()
    }

    async fn derive(
        &mut self,
        bindings: &Bindings<S::Term>,
        premises: Premises<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        let triple = self
            .clause
            .head
            .ground(bindings)
            .ok_or(ReasoningError::UnsupportedRule(self.clause.id))?;
        // Reflexive schema facts make many rules restate one of their premises.
        if premises.iter().any(|premise| *premise == triple) {
            return Ok(());
        }
        let inference = Inference {
            triple,
            evidence: Evidence::Rule {
                rule: self.clause.id,
                premises,
            },
        };
        self.staging.stage(self.store, inference).await
    }
    fn cancel(&self) -> Result<(), ReasoningError<S::Error>> {
        if self.store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}
