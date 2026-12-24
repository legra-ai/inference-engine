//! Every match of the premises of one rule, over any store.
#[cfg(test)]
mod tests;
use super::{
    Limit, ReasoningError, ReasoningStore, TripleCursor, TripleSource,
    program::{Atom, Bindings, Relation, Rule},
    triple_terms,
};
use crate::lookahead::{AHEAD, Lookahead};
use std::{collections::VecDeque, future::Future, num::NonZeroU64};

/// Partial matches that share one probe of the next premise.
const GROUP_ROWS: usize = 256;
/// Partial matches held at the same time, for each premise.
const HELD_ROWS: usize = 4096;

/// Rows of one snapshot of the store.
type Rows<S> = <<S as ReasoningStore>::Snapshot as TripleSource>::Cursor;

/// What to do with a match.
pub(super) trait Matches<S: ReasoningStore>: Send {
    type Error: From<ReasoningError<S::Error>> + Send;
    /// The bindings have a value for each variable of a premise.
    fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// What the joins of one phase have in common.
pub(super) struct Joins<'a, S, M> {
    pub store: &'a mut S,
    pub matches: &'a mut M,
    pub examined: &'a mut u64,
    pub limit: NonZeroU64,
}
impl<S: ReasoningStore, M: Matches<S>> Joins<'_, S, M> {
    /// Find every match in one relation.
    pub async fn apply(
        &mut self,
        rule: &Rule<S::Term>,
        relation: &S::Snapshot,
    ) -> Result<(), M::Error> {
        self.cancel()?;
        if rule.premises.is_empty() {
            return self.found(rule, rule.unbound()).await;
        }
        let rows = relation.scan(rule.premises[0].probe(&rule.unbound())).await;
        let rows = rows.map_err(ReasoningError::Storage)?;
        self.apply_from(0, rows, rule, |_| relation).await
    }
    /// Find the matches in which the premise `first` has one of `rows`. Each other
    /// premise reads its own relation.
    pub async fn apply_from<'r>(
        &mut self,
        first: usize,
        rows: Rows<S>,
        rule: &'r Rule<S::Term>,
        relation: impl Fn(usize) -> &'r S::Snapshot,
    ) -> Result<(), M::Error>
    where
        S::Snapshot: 'r,
    {
        // No statistics exist for a store of any kind, so the form decides.
        let order = rule.order(first, |premise, known| {
            triple_terms::rank(&rule.premises[premise], known)
        });
        let steps = order.into_iter().map(|premise| Step {
            premise: &rule.premises[premise],
            relation: relation(premise),
        });
        // bounded: one per premise of a finite rule.
        let steps: Vec<_> = steps.collect();
        let join = Join {
            rule,
            steps: &steps,
        };
        join.run(rows, self).await
    }
    /// Find the matches in one relation in which some variables have a value already.
    pub async fn apply_to(
        &mut self,
        known: Bindings<S::Term>,
        rule: &Rule<S::Term>,
        relation: &S::Snapshot,
    ) -> Result<(), M::Error> {
        self.cancel()?;
        let bound = known.iter().map(Option::is_some).collect();
        let premises = (0..rule.premises.len()).collect();
        let order = rule.order_of(premises, bound, |premise, known| {
            triple_terms::rank(&rule.premises[premise], known)
        });
        let steps = order.into_iter().map(|premise| Step {
            premise: &rule.premises[premise],
            relation,
        });
        // bounded: one per premise of a finite rule.
        let steps: Vec<_> = steps.collect();
        let join = Join {
            rule,
            steps: &steps,
        };
        join.extend(0, vec![known], self).await
    }
    async fn found(
        &mut self,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), M::Error> {
        self.matches.found(self.store, rule, bindings).await
    }
    async fn read(
        &mut self,
        rows: &mut Rows<S>,
        probe: &[Option<S::Term>; 3],
    ) -> Result<Option<[S::Term; 3]>, ReasoningError<S::Error>> {
        self.cancel()?;
        let row = rows.next().await.map_err(ReasoningError::Storage)?;
        self.cancel()?;
        let Some(row) = row else {
            return Ok(None);
        };
        self.examine().await?;
        let mut fields = probe.iter().zip(&row);
        if fields.any(|(bound, term)| bound.as_ref().is_some_and(|bound| bound != term)) {
            return Err(ReasoningError::InvalidProbe);
        }
        Ok(Some(row))
    }
    pub(super) async fn examine(&mut self) -> Result<(), ReasoningError<S::Error>> {
        if *self.examined >= self.limit.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Matches));
        }
        *self.examined += 1;
        crate::cooperative::checkpoint(*self.examined).await;
        self.cancel()
    }
    fn cancel(&self) -> Result<(), ReasoningError<S::Error>> {
        if self.store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Consecutive partial matches for which the next premise looks up the same rows.
struct Group<T> {
    probe: [Option<T>; 3],
    // bounded: GROUP_ROWS partial matches.
    found: Vec<Bindings<T>>,
}
/// Divides partial matches into groups.
struct Groups<'a, T> {
    premise: &'a Atom<T>,
    // bounded: HELD_ROWS partial matches.
    found: std::iter::Peekable<std::vec::IntoIter<Bindings<T>>>,
}
impl<T: Clone + Eq> Iterator for Groups<'_, T> {
    type Item = Group<T>;
    fn next(&mut self) -> Option<Group<T>> {
        let first = self.found.next()?;
        let probe = self.premise.probe(&first);
        let mut found = vec![first];
        while found.len() < GROUP_ROWS
            && let Some(next) = self.found.next_if(|next| self.premise.probe(next) == probe)
        {
            found.push(next);
        }
        Some(Group { probe, found })
    }
}

/// One premise, and the relation that it reads.
pub(super) struct Step<'a, P: TripleSource> {
    pub premise: &'a Atom<P::Term>,
    pub relation: &'a P,
}
/// One rule, with its premises in the order in which to read them.
///
/// The rows of the first premise are read once. For each other premise, partial
/// matches that lead to the same probe share it, and the next few probes start while
/// the current one is read. Both only save time: rows can come in any order.
struct Join<'a, S: ReasoningStore> {
    rule: &'a Rule<S::Term>,
    steps: &'a [Step<'a, S::Snapshot>],
}
impl<'a, S: ReasoningStore> Join<'a, S> {
    async fn run<M: Matches<S>>(
        &self,
        mut rows: Rows<S>,
        joins: &mut Joins<'_, S, M>,
    ) -> Result<(), M::Error> {
        let premise = self.steps[0].premise;
        let unbound = self.rule.unbound();
        let probe = premise.probe(&unbound);
        // How reading ended, reported after the rows read before it.
        let mut end = None;
        while end.is_none() {
            // bounded: HELD_ROWS partial matches.
            let mut found = Vec::new();
            while end.is_none() && found.len() < HELD_ROWS {
                match joins.read(&mut rows, &probe).await {
                    Ok(Some(row)) => found.extend(premise.bind(&row, unbound.clone())),
                    Ok(None) => end = Some(Ok(())),
                    Err(error) => end = Some(Err(error)),
                }
            }
            self.extend(1, found, joins).await?;
        }
        Ok(end.unwrap_or(Ok(()))?)
    }

    /// Extend partial matches by the premises from `depth` on.
    ///
    /// Each level holds partial matches for one premise. A level that has enough of them
    /// for the next premise waits until that one is done, so memory is bounded for each
    /// premise, and the levels are not on the stack of the thread.
    async fn extend<M: Matches<S>>(
        &self,
        depth: usize,
        found: Vec<Bindings<S::Term>>,
        joins: &mut Joins<'_, S, M>,
    ) -> Result<(), M::Error> {
        // bounded: one per premise of a finite rule.
        let mut levels = Vec::new();
        self.enter(depth, found, &mut levels, joins).await?;
        while let Some(level) = levels.last_mut() {
            let more = self.fill(level, joins).await?;
            let (depth, next) = (level.depth + 1, std::mem::take(&mut level.next));
            if !more {
                levels.pop();
            }
            self.enter(depth, next, &mut levels, joins).await?;
        }
        Ok(())
    }
    /// Start with the premise at `depth`, or hand over the matches after the last one.
    async fn enter<'b, M: Matches<S>>(
        &'b self,
        depth: usize,
        found: Vec<Bindings<S::Term>>,
        levels: &mut Vec<Level<'b, S::Snapshot>>,
        joins: &mut Joins<'_, S, M>,
    ) -> Result<(), M::Error> {
        if let Some(step) = self.steps.get(depth) {
            if !found.is_empty() {
                let reading = match step.premise.relation {
                    Relation::TripleTerm => Reading::Terms(step, found.into_iter()),
                    _ => Reading::Rows(Probes::new(step, found), None),
                };
                levels.push(Level {
                    depth,
                    reading,
                    next: Vec::new(),
                });
            }
            return Ok(());
        }
        for bindings in found {
            joins.found(self.rule, bindings).await?;
        }
        Ok(())
    }
    /// Read a premise until there is enough for the next one. `false` at its end.
    async fn fill<M: Matches<S>>(
        &self,
        level: &mut Level<'_, S::Snapshot>,
        joins: &mut Joins<'_, S, M>,
    ) -> Result<bool, M::Error> {
        let last = level.depth + 1 == self.steps.len();
        let (probes, open) = match &mut level.reading {
            Reading::Rows(probes, open) => (probes, open),
            Reading::Terms(step, waiting) => {
                for bindings in waiting {
                    let Some(bindings) = joins.look_into(step, bindings).await? else {
                        continue;
                    };
                    if last {
                        joins.found(self.rule, bindings).await?;
                        continue;
                    }
                    level.next.push(bindings);
                    if level.next.len() >= HELD_ROWS {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
        };
        loop {
            if open.is_none() {
                let Some((group, rows)) = probes.next().await else {
                    return Ok(false);
                };
                *open = Some((group, rows.map_err(ReasoningError::Storage)?));
            }
            let Some((group, rows)) = open else {
                unreachable!("a probe was opened");
            };
            let Some(row) = joins.read(rows, &group.probe).await? else {
                *open = None;
                continue;
            };
            for (index, bindings) in group.found.iter().enumerate() {
                if index > 0 {
                    joins.examine().await?;
                }
                let premise = probes.step.premise;
                let Some(bindings) = premise.bind(&row, bindings.clone()) else {
                    continue;
                };
                if last {
                    joins.found(self.rule, bindings).await?;
                } else {
                    level.next.push(bindings);
                }
            }
            if level.next.len() >= HELD_ROWS {
                return Ok(true);
            }
        }
    }
}

/// Partial matches on their way through one premise.
struct Level<'a, P: TripleSource> {
    depth: usize,
    reading: Reading<'a, P>,
    /// Matches for the premise after it.
    // bounded: HELD_ROWS partial matches and those of one row.
    next: Vec<Bindings<P::Term>>,
}

/// How the matches of one premise are found.
enum Reading<'a, P: TripleSource> {
    /// By probes. The second part is the probe that is being read, and the matches that
    /// it is for.
    Rows(Probes<'a, P>, Option<(Group<P::Term>, P::Cursor)>),
    /// By looking into the triple term that each partial match has.
    Terms(
        &'a Step<'a, P>,
        // bounded: HELD_ROWS partial matches and those of one row.
        std::vec::IntoIter<Bindings<P::Term>>,
    ),
}

/// The probes of one premise, a few of them started ahead.
struct Probes<'a, P: TripleSource> {
    step: &'a Step<'a, P>,
    waiting: Groups<'a, P::Term>,
    // bounded: AHEAD groups of the partial matches that the caller held.
    groups: VecDeque<Group<P::Term>>,
    started: Lookahead<'a, Result<P::Cursor, P::Error>>,
}
impl<'a, P: TripleSource> Probes<'a, P> {
    fn new(step: &'a Step<'a, P>, found: Vec<Bindings<P::Term>>) -> Self {
        Self {
            step,
            waiting: Groups {
                premise: step.premise,
                found: found.into_iter().peekable(),
            },
            groups: VecDeque::new(),
            started: Lookahead::new(),
        }
    }
    async fn next(&mut self) -> Option<(Group<P::Term>, Result<P::Cursor, P::Error>)> {
        while self.started.len() < AHEAD
            && let Some(group) = self.waiting.next()
        {
            let probe = self.step.relation.scan(group.probe.clone());
            self.started.start(probe).await;
            self.groups.push_back(group);
        }
        Some((self.groups.pop_front()?, self.started.next().await?))
    }
}
