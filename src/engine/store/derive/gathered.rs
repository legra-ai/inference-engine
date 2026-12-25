//! Rules whose matches need every value before something follows: those that calculate, those
//! that say that something is absent, and those that define a relation of the program.
use super::{
    super::{
        Env,
        key::{Key, Order},
        run::{KeySession, Keys},
        tuples::TupleNames,
    },
    presence::Runs,
    round::Round,
    table::Table,
    worker::{Derived, Seen, Worker},
};
use crate::{
    engine::id::Id,
    reasoning::program::{Atom, Relation, Rule, Slot},
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, sync::Arc};

/// Values that a rule required to be absent, for a check at the end: the number of the
/// negation, the [name](TupleNames) of the values, and one of these with its place from 1 on.
/// A row with place 0 stands for values that are their own name.
pub(in crate::engine::store) type UsedRow = [u64; 5];
type Used = ColumnRun<UsedRow, 5, Env>;
type UsedSession = ColumnSession<UsedRow, 5, Env>;

impl Atom<Id> {
    /// The row that says that this holds for a match.
    pub(in crate::engine::store) fn sought(&self, names: &TupleNames, bindings: &[Id]) -> Key {
        // bounded: the positions of one relation.
        let values: Vec<_> = self.slots.iter().map(|slot| slot.value(bindings)).collect();
        match self.relation {
            Relation::Own(relation) => names.row(relation, &values),
            _ => {
                let triple = values.try_into().expect("a triple has three terms");
                Key::new(Order::Pos, triple)
            }
        }
    }
    /// Each variable once.
    pub(in crate::engine::store) fn variables(&self) -> Vec<usize> {
        // bounded: the positions of one relation.
        let mut variables = Vec::new();
        for slot in &self.slots {
            if let Slot::Variable(variable) = slot
                && !variables.contains(variable)
            {
                variables.push(*variable);
            }
        }
        variables
    }
}

/// What a match must not have.
struct Absence {
    atom: Atom<Id>,
    /// Where such a row would be.
    // bounded: the runs of a relation.
    runs: Vec<Keys>,
    /// The number of the negation and its variables, if later facts can make it wrong.
    watched: Option<(u64, Vec<usize>)>,
}
/// What is done with the matches of a rule.
pub(super) struct Gathered {
    // bounded: the negated premises of one finite rule.
    absences: Vec<Absence>,
    /// The relation that the rule defines, if its conclusion is no fact.
    defines: Option<Atom<Id>>,
}
impl Gathered {
    /// Whether something is left beside facts.
    pub fn writes(&self) -> bool {
        self.defines.is_some() || self.absences.iter().any(|a| a.watched.is_some())
    }
    /// `None` for a rule whose last premise is enough to conclude.
    pub fn new(rule: &Rule<Id>, runs: &Runs) -> Option<Self> {
        let is_simple = rule.calculations.is_empty() && !rule.has_negation();
        if is_simple && rule.defines().is_none() {
            return None;
        }
        let absences = rule.negations.iter().map(|negation| Absence {
            atom: negation.atom.clone(),
            runs: runs.excluding(negation.atom.relation),
            watched: negation
                .watched
                .map(|number| (number as u64, negation.atom.variables())),
        });
        Some(Self {
            absences: absences.collect(),
            defines: rule.defines().map(|_| rule.head.clone()),
        })
    }
}

/// What a round has beside new facts.
pub(in crate::engine::store) struct Aside {
    /// New rows of the relations of the program.
    pub own: Keys,
    pub used: Used,
}
/// The same while it is sorted.
pub(super) struct Sorting {
    own: KeySession,
    used: UsedSession,
}
impl Sorting {
    /// `known` are the rows that the relations of the program have.
    pub fn new(env: &Arc<Env>, known: &[Keys]) -> Self {
        let mut own = ColumnSession::with_storage(env.budget.plan(), env.clone()).distinct();
        for keys in known {
            own = own.without(keys.clone());
        }
        // The facts of the round take the room of a large sort.
        let used = ColumnSession::with_storage(env.budget.small_plan(), env.clone());
        Self {
            own,
            used: used.distinct(),
        }
    }
    pub fn fork(&self) -> Self {
        Self {
            own: self.own.fork(),
            used: self.used.fork(),
        }
    }
    pub fn with_workers(self, workers: usize) -> Self {
        Self {
            own: self.own.with_workers(workers),
            used: self.used.with_workers(workers),
        }
    }
    pub async fn join(&mut self, other: Self) -> io::Result<()> {
        self.own.join(other.own).await?;
        Ok(self.used.join(other.used).await?)
    }
    pub async fn finish(self) -> io::Result<Aside> {
        Ok(Aside {
            own: self.own.finish().await?,
            used: self.used.finish().await?,
        })
    }
}
/// What one worker adds to it.
pub(super) struct Writing {
    sorting: Sorting,
    /// Rows on their way.
    // bounded: some for each match of one group.
    own: Vec<Key>,
    // bounded: as `own`.
    used: Vec<UsedRow>,
    seen: Seen,
}
impl Writing {
    pub fn new(sorting: Sorting, rows: u64) -> Self {
        Self {
            sorting,
            own: Vec::new(),
            used: Vec::new(),
            seen: Seen::new(rows),
        }
    }
    async fn define(
        &mut self,
        names: &TupleNames,
        head: &Atom<Id>,
        group: &Table,
    ) -> io::Result<()> {
        for bindings in group.rows() {
            let row = head.sought(names, bindings);
            if self.seen.is_new(row) {
                self.own.push(row);
            }
        }
        self.sorting.own.extend(&self.own).await?;
        self.own.clear();
        Ok(())
    }
    async fn remember(
        &mut self,
        names: &TupleNames,
        (number, variables): &(u64, Vec<usize>),
        group: &Table,
    ) -> io::Result<()> {
        // bounded: the variables of one negation.
        let mut values = Vec::with_capacity(variables.len());
        for bindings in group.rows() {
            values.clear();
            values.extend(variables.iter().map(|variable| bindings[*variable]));
            let [first, second] = names.name(&values);
            if values.len() <= TupleNames::PLAIN {
                self.used.push([*number, first, second, 0, 0]);
                continue;
            }
            for (value, place) in values.iter().zip(1..) {
                self.used
                    .push([*number, first, second, place, value.number()]);
            }
        }
        self.sorting.used.extend(&self.used).await?;
        self.used.clear();
        Ok(())
    }
    pub async fn flush(mut self) -> io::Result<Sorting> {
        self.sorting.own.flush().await?;
        self.sorting.used.flush().await?;
        Ok(self.sorting)
    }
}

impl Worker {
    /// Do what a rule says with complete matches, and empty them.
    pub(super) async fn complete(
        &mut self,
        round: &Round,
        number: usize,
        group: &mut Table,
    ) -> io::Result<()> {
        let join = &round.joins[number];
        let Some(gathered) = &join.gathered else {
            unreachable!("other rules conclude from their last premise");
        };
        if !join.rule.calculations.is_empty() {
            let calculator = self.calculator.as_mut();
            let calculator = calculator.ok_or_else(|| {
                io::Error::other("a round with calculations has nothing to calculate with")
            })?;
            *group = calculator.apply(&join.rule, group).await?;
        }
        for absence in &gathered.absences {
            *group = self.without_excluded(round, absence, group).await?;
        }
        if let Some(writing) = &mut self.writing {
            let names = &round.env.tuples;
            for watched in gathered.absences.iter().filter_map(|a| a.watched.as_ref()) {
                writing.remember(names, watched, group).await?;
            }
            if let Some(head) = &gathered.defines {
                writing.define(names, head, group).await?;
            }
        }
        if gathered.defines.is_none() {
            // Every value is known, so no field comes from the last row.
            let row = [Id::MIN; 3];
            for bindings in group.rows() {
                if self.concludes(round, join, &row, bindings) == Derived::Waiting {
                    self.deliver(round, join, &row, bindings).await?;
                }
            }
        }
        group.clear();
        Ok(())
    }
    /// The matches for which a row does not exist.
    async fn without_excluded(
        &mut self,
        round: &Round,
        absence: &Absence,
        group: &Table,
    ) -> io::Result<Table> {
        let names = &round.env.tuples;
        let sought = group.rows().map(|row| absence.atom.sought(names, row));
        // bounded: one for each match of a group.
        let mut sought: Vec<_> = sought.zip(0..).collect();
        sought.sort_unstable();
        self.matches += sought.len() as u64;
        // bounded: as `sought`.
        let mut excluded = vec![false; group.len()];
        for keys in &absence.runs {
            let Some((first, _)) = sought.first() else {
                break;
            };
            let mut rows = self.cursors.take(keys);
            rows.restart(*first..);
            for (key, place) in &sought {
                match rows.seek(key).await? {
                    Some(found) => excluded[*place as usize] |= found[0] == *key,
                    None => break,
                }
            }
            self.cursors.give(keys.clone(), rows);
        }
        if absence.atom.relation == Relation::Triple {
            for (key, place) in &sought {
                // No rule reads a fact that the caller has refuted.
                excluded[*place as usize] &= !round.hides(&key.triple(Order::Pos));
            }
        }
        let mut left = Table::new(group.width());
        for (row, _) in group
            .rows()
            .zip(&excluded)
            .filter(|(_, excluded)| !**excluded)
        {
            left.push(row);
        }
        Ok(left)
    }
}
