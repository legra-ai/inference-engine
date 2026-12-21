//! Which runs each premise of a rule reads.
use super::{
    super::{
        Env,
        key::{KeyRange, Order},
        relation::View,
        run::{Keys, Run},
    },
    rule::{Projection, Step},
};
use crate::{
    cli::id::Id,
    reasoning::program::{Atom, Rule},
};
use std::{cmp::Ordering, sync::Arc};

/// One rule driven by the rows of one premise.
pub(super) struct Join {
    pub rule: Rule<Id>,
    // bounded: one per premise of a finite rule.
    pub steps: Vec<Step>,
    pub conclusion: Projection,
    /// The premises that can have the same row as the conclusion.
    // bounded: as `steps`.
    pub restated: Vec<Projection>,
    /// The runs that each step reads. The first are the driving ones.
    pub sources: Vec<Arc<[Arc<Run>]>>,
}
/// The runs of a round, by when they were added.
struct Runs {
    current: Arc<[Arc<Run>]>,
    /// The runs that every rule has read before, if there are any.
    old: Option<Arc<[Arc<Run>]>>,
    added: Arc<[Arc<Run>]>,
}
impl Runs {
    /// What a premise reads in the join for the added rows of another one: the ones
    /// before that read the earlier rows, and the ones after it all, so that no
    /// combination is found twice.
    fn of(&self, premise: usize, added: usize) -> &Arc<[Arc<Run>]> {
        match (premise.cmp(&added), &self.old) {
            (_, None) | (Ordering::Greater, _) => &self.current,
            (Ordering::Equal, _) => &self.added,
            (Ordering::Less, Some(old)) => old,
        }
    }
}
/// Some rows that drive a join, for one worker.
pub(super) struct Part {
    pub join: usize,
    pub keys: Keys,
    pub range: super::Bounds,
}
impl Join {
    pub fn all(rules: &[Rule<Id>], view: &View, earlier: Option<&View>) -> Vec<Self> {
        let runs = Runs {
            current: view.runs().into(),
            old: earlier.map(|earlier| earlier.runs().into()),
            added: earlier
                .map_or_else(|| view.runs(), |earlier| view.added(earlier))
                .into(),
        };
        rules
            .iter()
            .flat_map(|rule| Self::of(rule, &runs))
            .collect()
    }
    fn of(rule: &Rule<Id>, runs: &Runs) -> Vec<Self> {
        // Without an earlier view, one join reads everything.
        let joins = if runs.old.is_some() {
            rule.premises.len()
        } else {
            1
        };
        let joins = (0..joins).filter_map(|added| Self::over(rule, runs, added));
        joins.collect()
    }
    /// The join for the added rows of one premise. `None` if a premise has no rows.
    fn over(rule: &Rule<Id>, runs: &Runs, added: usize) -> Option<Self> {
        let rows = rule.premises.iter().enumerate().map(|(premise, atom)| {
            let range = Self::covered(atom.constants());
            let runs = runs.of(premise, added).iter();
            let rows = runs.map(|run| run.keys.estimate(range)).sum::<u64>();
            (rows > 0).then_some(rows)
        });
        let rows = rows.collect::<Option<Vec<_>>>()?;
        // The premise with the fewest rows comes first, whether these are new or not.
        let first = (0..rows.len()).min_by_key(|premise| rows[*premise])?;
        let steps = rule.steps(first, &rows);
        let last = &steps[steps.len() - 1];
        let restated = rule
            .premises
            .iter()
            .filter(|atom| atom.can_equal(&rule.head));
        let source = |step: &Step| runs.of(step.premise, added).clone();
        Some(Self {
            rule: rule.clone(),
            conclusion: Projection::new(&rule.head, last),
            restated: restated.map(|atom| Projection::new(atom, last)).collect(),
            sources: steps.iter().map(source).collect(),
            steps,
        })
    }
    /// The rows in `Pos` order that can have some constants. An object without a
    /// predicate is looked at row by row.
    fn covered([_, predicate, object]: [Option<Id>; 3]) -> KeyRange {
        Order::Pos.range(&[None, predicate, predicate.and(object)])
    }
    /// Reflexive schema facts make many rules restate one of their premises.
    pub fn restates(&self, triple: &[Id; 3], row: &[Id; 3], earlier: &[Id]) -> bool {
        let mut premises = self.restated.iter();
        premises.any(|premise| premise.row(row, earlier) == *triple)
    }
    /// The rows of all premises of a match, in the order of the rule.
    pub fn premises(&self, row: &[Id; 3], earlier: &[Id]) -> Vec<[Id; 3]> {
        let last = &self.steps[self.steps.len() - 1];
        let premises = self.rule.premises.iter();
        premises
            .map(|atom| Projection::new(atom, last).row(row, earlier))
            .collect()
    }
    /// Whether the premise at `depth` completes a match.
    pub fn is_last(&self, depth: usize) -> bool {
        depth + 1 == self.steps.len()
    }
    /// The premise whose rows drive the join.
    fn driving(&self) -> &Atom<Id> {
        &self.rule.premises[self.steps[0].premise]
    }
    /// Divide the driving rows. Few rows can still have many matches, so also they
    /// make several parts.
    pub fn parts(&self, join: usize, env: &Env) -> Vec<Part> {
        /// Rows that are worth a part of their own.
        const LEAST: u64 = 4096;
        let range = Self::covered(self.driving().constants());
        let runs = self.sources[0]
            .iter()
            .map(|run| (run, run.keys.estimate(range)));
        // bounded: the runs of a relation.
        let runs: Vec<_> = runs.filter(|(_, rows)| *rows > 0).collect();
        let rows: u64 = runs.iter().map(|(_, rows)| rows).sum();
        let most = (rows / (8 * env.budget.workers() as u64)).max(LEAST);
        let parts = runs.into_iter().flat_map(|(run, _)| {
            let ranges = run.keys.split(range, most).into_iter();
            ranges.map(|range| Part {
                join,
                keys: run.keys.clone(),
                range,
            })
        });
        parts.collect()
    }
}
