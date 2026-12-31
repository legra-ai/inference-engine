//! Which runs each premise of a rule reads.
use super::{
    super::{
        Env,
        equality::{DraftedRow, Written},
        key::{KeyRange, Order},
        run::Keys,
    },
    filters::Calculations,
    gathered::Gathered,
    presence::{Runs, Sources},
    rule::{Projection, Size, Step},
    triangle::{Driving, Triangle},
};
use crate::{
    engine::id::Id,
    reasoning::program::{Atom, Rule},
};
use std::{borrow::Cow, io, sync::Arc};

/// One rule driven by the rows of one premise.
pub(super) struct Join {
    /// Without its calculations.
    pub rule: Rule<Id>,
    pub calculations: Calculations,
    // bounded: one per premise of a finite rule.
    pub steps: Vec<Step>,
    /// The fact that follows. `None` if the rule defines a relation of the program.
    pub conclusion: Option<Projection>,
    /// The premises that can have the same row as the conclusion.
    // bounded: as `steps`.
    pub restated: Vec<Projection>,
    /// The runs that each step reads. The first are the driving ones.
    pub sources: Vec<Sources>,
    pub role: Role,
    /// What happens once every value is known, if the last premise is not enough.
    pub gathered: Option<Gathered>,
    /// The literals that its conclusion names, if somebody asks whether they are written.
    pub written: Option<Written>,
}
/// Whether a join has work of its own.
pub(super) enum Role {
    Alone,
    /// The join after this one has the same first step. Each match of that goes on with
    /// the one of the two that has fewer rows to read.
    Choosing(Driving),
    /// A join before this one gives it some matches: it chooses, or they have a value that
    /// cannot be calculated ahead.
    Chosen,
}
/// Some rows that drive a join, for one worker.
pub(super) struct Part {
    pub join: usize,
    pub keys: Keys,
    pub order: Order,
    pub range: super::Bounds,
}
impl Join {
    /// The joins that can have a match in this round, in which `checks` derive nothing.
    pub async fn all(
        env: &Arc<Env>,
        rules: &[Cow<'_, Rule<Id>>],
        mut runs: Runs,
        checks: bool,
    ) -> io::Result<Vec<Self>> {
        let mut joins = Vec::new();
        for rule in rules.iter().map(AsRef::as_ref) {
            // Without an earlier view, one join reads everything.
            let driven = if runs.has_old() {
                rule.premises.len()
            } else {
                1
            };
            if rule.premises.is_empty() {
                // Its only match does not depend on any fact, so it comes once.
                if !runs.has_old() {
                    joins.push(Self::new(rule, Vec::new(), &runs, 0));
                }
                continue;
            }
            for added in 0..driven {
                let Some((join, waiting)) = Self::over(rule, &mut runs, added).await? else {
                    continue;
                };
                match Triangle::of(&join) {
                    Some(triangle) if checks && triangle.is_wide(&join, &mut runs).await? => {
                        joins.extend(triangle.joins(rule, &runs, env).await?);
                    }
                    _ => {
                        joins.push(join);
                        joins.extend(waiting);
                    }
                }
            }
        }
        Ok(joins)
    }
    /// The join for the added rows of one premise, and those for matches whose values cannot
    /// be calculated ahead. `None` if a premise has no rows.
    async fn over(
        rule: &Rule<Id>,
        runs: &mut Runs,
        added: usize,
    ) -> io::Result<Option<(Self, Vec<Self>)>> {
        let mut rows = Vec::with_capacity(rule.premises.len());
        for (premise, atom) in rule.premises.iter().enumerate() {
            let range = Self::covered(atom.constants());
            match runs.rows(atom.relation, (premise, added), range).await? {
                Some(count) => rows.push(Size::of(count)),
                None => return Ok(None),
            }
        }
        for (premise, atom) in rule.premises.iter().enumerate() {
            if rows[premise].rows >= Size::LARGE && rule.has_other_columns(premise) {
                let range = Self::covered(atom.constants());
                let place = (premise, added);
                rows[premise].alike = runs.alike(atom.relation, place, range).await?;
            }
        }
        let Some(steps) = rule.best_steps(&rows) else {
            return Ok(None);
        };
        let waiting = rule.steps_without_ahead(&steps, &rows).into_iter();
        let waiting = waiting.map(|steps| Self {
            role: Role::Chosen,
            ..Self::new(rule, steps, runs, added)
        });
        // bounded: one per premise of a finite rule.
        let waiting = waiting.collect();
        Ok(Some((Self::new(rule, steps, runs, added), waiting)))
    }
    /// How many joins after this one is the one for matches whose values cannot be calculated
    /// before the premise at `depth`.
    pub fn waits(&self, depth: usize) -> usize {
        let steps = self.steps[..=depth].iter();
        steps.filter(|step| !step.ahead.is_empty()).count()
    }
    pub fn new(rule: &Rule<Id>, steps: Vec<Step>, runs: &Runs, added: usize) -> Self {
        let gathered = Gathered::new(rule, runs);
        let last = steps.last().filter(|_| gathered.is_none());
        let restated = rule.premises.iter().filter(|atom| rule.can_restate(atom));
        let source = |step: &Step| {
            let relation = rule.premises[step.premise].relation;
            runs.of(relation, step.premise, added).clone()
        };
        let mut rule = rule.clone();
        let calculations = std::mem::take(&mut rule.calculations);
        Self {
            calculations: Calculations::new(calculations, &steps, rule.variables),
            conclusion: rule
                .defines()
                .is_none()
                .then(|| Projection::new(&rule.head, last)),
            restated: restated.map(|atom| Projection::new(atom, last)).collect(),
            sources: steps.iter().map(source).collect(),
            steps,
            role: Role::Alone,
            gathered,
            written: None,
            rule,
        }
    }
    /// The rows in `Pos` order that can have some constants. An object without a
    /// predicate is looked at row by row.
    pub fn covered([_, predicate, object]: [Option<Id>; 3]) -> KeyRange {
        Order::Pos.range(&[None, predicate, predicate.and(object)])
    }
    /// The fact that a match derives.
    #[inline]
    pub fn conclude(&self, row: &[Id; 3], earlier: &[Id]) -> [Id; 3] {
        let conclusion = self.conclusion.as_ref();
        let conclusion = conclusion.expect("other rules conclude no fact");
        conclusion.row(row, earlier)
    }
    /// The conclusion of a match counts.
    #[inline]
    pub fn tell(&self, triple: [Id; 3], told: &mut Vec<DraftedRow>) {
        if let Some(written) = &self.written {
            written.tell(triple, told);
        }
    }
    /// Whether the rule can conclude this.
    #[inline]
    pub fn allows(&self, triple: &[Id; 3]) -> bool {
        !self.rule.only_rdf || Id::are_rdf(triple)
    }
    /// Reflexive schema facts make many rules restate one of their premises.
    pub fn restates(&self, triple: &[Id; 3], row: &[Id; 3], earlier: &[Id]) -> bool {
        let mut premises = self.restated.iter();
        premises.any(|premise| premise.row(row, earlier) == *triple)
    }
    /// The facts that a match uses, in the order of the rule.
    pub fn premises(&self, row: &[Id; 3], earlier: &[Id]) -> Vec<[Id; 3]> {
        let last = self.steps.last().filter(|_| self.gathered.is_none());
        let premises = self.rule.premises.iter();
        let facts = premises.filter(|atom| atom.relation.has_facts());
        facts
            .map(|atom| Projection::new(atom, last).row(row, earlier))
            .collect()
    }
    /// Whether the rule concludes from the rows of the premise at `depth`.
    pub fn is_last(&self, depth: usize) -> bool {
        depth + 1 == self.steps.len() && self.gathered.is_none()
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
        if self.steps.is_empty() {
            return Vec::new();
        }
        let covered = Self::covered(self.driving().constants());
        let own = self.sources[0].iter().map(|run| run.keys.clone());
        let (keys, order, range) = match &self.role {
            Role::Alone => (own.collect(), Order::Pos, covered),
            Role::Choosing(driving) => (driving.keys.clone(), driving.order, KeyRange::ALL),
            Role::Chosen => return Vec::new(),
        };
        // bounded: the runs of a relation.
        let runs: Vec<(Keys, u64)> = keys
            .into_iter()
            .map(|keys| {
                let rows = keys.estimate(range);
                (keys, rows)
            })
            .filter(|(_, rows)| *rows > 0)
            .collect();
        let rows: u64 = runs.iter().map(|(_, rows)| rows).sum();
        let most = (rows / (8 * env.budget.workers() as u64)).max(LEAST);
        let parts = runs.into_iter().flat_map(|(keys, _)| {
            let ranges = keys.split(range, most).into_iter();
            ranges.map(move |range| Part {
                join,
                keys: keys.clone(),
                order,
                range,
            })
        });
        parts.collect()
    }
}
