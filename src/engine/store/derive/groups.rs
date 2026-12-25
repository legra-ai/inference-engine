//! `GROUP`: puts the matches of a rule in groups, and calculates a row for each group.
//!
//! Every worker writes some rows for each match: which group and which solution it is, and the
//! values that the aggregates read. All rows are sorted by group, so one pass over them has one
//! group at a time, however many matches there are.
use super::{
    super::{Env, tuples::TupleNames},
    calculate::{Calculating, Calculator},
    table::Table,
};
use crate::{
    engine::id::Id,
    expressions::{Accumulator, Aggregate, Aggregated},
    reasoning::program::{Grouping, Relation, Rule},
};
use sort_governor::{ColumnCursor, ColumnRun};
use std::io;

/// The relation, the [name](TupleNames) of the keys, a place, a value, and the name of the
/// solution if equal values count each time.
///
/// Place 0 stands for the solution itself. The next ones are for the keys, and the others for
/// the aggregates that read a variable.
pub(in crate::engine::store) type GroupedRow = [u64; 7];
/// Sorted rows of some groupings.
pub(in crate::engine::store) type GroupedRows = ColumnRun<GroupedRow, 7, Env>;

/// A rule that puts its matches in groups.
#[derive(Clone)]
pub(in crate::engine::store) struct GroupingRule {
    /// The relation that has the groups.
    pub relation: usize,
    pub grouping: Grouping,
}
impl GroupingRule {
    pub fn of(rule: &Rule<Id>) -> Option<Self> {
        let Relation::Group(relation) = rule.head.relation else {
            return None;
        };
        let grouping = rule.grouping.clone()?;
        Some(Self { relation, grouping })
    }
    /// The rows for some matches.
    pub(super) fn rows(&self, names: &TupleNames, matches: &Table, rows: &mut Vec<GroupedRow>) {
        let Self { relation, grouping } = self;
        let mut aggregates = grouping.aggregates.iter();
        let counts = aggregates.any(|(_, input)| input.is_none());
        // bounded: the variables of one finite rule.
        let (mut keys, mut solution) = (Vec::new(), Vec::new());
        for row in matches.rows() {
            keys.clear();
            keys.extend(grouping.keys.iter().map(|variable| row[*variable]));
            solution.clear();
            solution.extend(grouping.solution.iter().map(|variable| row[*variable]));
            let [first, second] = names.name(&keys);
            let named = names.name(&solution);
            let place = |place: usize, value: u64, [a, b]: [u64; 2]| {
                [*relation as u64, first, second, place as u64, value, a, b]
            };
            rows.push(place(0, 0, if counts { named } else { [0; 2] }));
            for (key, at) in keys.iter().zip(1..) {
                rows.push(place(at, key.number(), [0; 2]));
            }
            for ((aggregate, input), at) in grouping.aggregates.iter().zip(1 + keys.len()..) {
                let Some(input) = input else {
                    continue;
                };
                let repeats = *aggregate == Aggregate::Sum;
                let solution = if repeats { named } else { [0; 2] };
                rows.push(place(at, row[*input].number(), solution));
            }
        }
    }
}

/// The row that stands for a group: its keys, and what was calculated.
pub(in crate::engine::store) struct GroupRow {
    /// The place of the rule among those of the [`Folding`].
    pub rule: usize,
    // bounded: as the columns of one relation.
    pub values: Vec<Id>,
}
/// A group of which the rows arrive.
struct Open {
    /// The relation and the name of the keys.
    name: [u64; 3],
    rule: usize,
    keys: Vec<Id>,
    values: Vec<Accumulator<Id>>,
}
/// A group of which all rows were read.
struct Complete {
    rule: usize,
    keys: Vec<Id>,
    values: Vec<Aggregated<Id>>,
}
impl Open {
    fn new(name: [u64; 3], rule: usize, grouping: &Grouping) -> Self {
        let aggregates = grouping.aggregates.iter();
        Self {
            name,
            rule,
            keys: vec![Id::MIN; grouping.keys.len()],
            values: aggregates
                .map(|(aggregate, _)| Accumulator::new(*aggregate))
                .collect(),
        }
    }
    /// `None` if an aggregate has an error, which leaves out the group.
    fn complete(self) -> Option<Complete> {
        let values = self.values.into_iter().map(Accumulator::finish);
        Some(Complete {
            rule: self.rule,
            keys: self.keys,
            values: values.collect::<Option<_>>()?,
        })
    }
}
/// Calculates the groups, some at a time.
pub(in crate::engine::store) struct Folding {
    // bounded: the rules of one finite program.
    rules: Vec<GroupingRule>,
    /// Whether a rule has a group.
    seen: Vec<bool>,
    rows: Option<ColumnCursor<GroupedRow, 7, Env>>,
    calculator: Calculator,
    open: Option<Open>,
    /// How many rows to have in memory.
    limit: usize,
    is_over: bool,
}
impl Folding {
    pub fn new(
        rules: Vec<GroupingRule>,
        rows: Option<&GroupedRows>,
        calculating: &Calculating,
        limit: usize,
    ) -> Self {
        Self {
            seen: vec![false; rules.len()],
            rules,
            rows: rows.map(ColumnRun::cursor),
            calculator: Calculator::new(calculating),
            open: None,
            limit: limit.max(1),
            is_over: false,
        }
    }
    /// The next groups. There is none only at the end.
    pub async fn next(&mut self) -> io::Result<Vec<GroupRow>> {
        while !self.is_over {
            let complete = self.read().await?;
            let groups = self.enter(complete).await?;
            if !groups.is_empty() {
                return Ok(groups);
            }
        }
        Ok(Vec::new())
    }
    async fn read(&mut self) -> io::Result<Vec<Complete>> {
        // bounded: `Self::limit` rows.
        let mut part: Vec<GroupedRow> = Vec::new();
        if let Some(rows) = &mut self.rows
            && let Some(known) = rows.fill().await?
        {
            let count = known.len().min(self.limit);
            part.extend(&known[..count]);
            rows.consume(count);
        }
        let mut complete = Vec::new();
        if part.is_empty() {
            self.is_over = true;
            complete.extend(self.open.take().and_then(Open::complete));
            for (place, GroupingRule { grouping, .. }) in self.rules.iter().enumerate() {
                if !self.seen[place] && grouping.is_always_there {
                    complete.extend(Open::new([0; 3], place, grouping).complete());
                }
            }
            return Ok(complete);
        }
        let wanted = part.iter().filter(|row| self.reads(row));
        let mut wanted: Vec<_> = wanted.map(|row| Id::from_number(row[4])).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let terms = self.calculator.terms(wanted).await?;
        for row in part {
            let [relation, first, second, place, value, ..] = row;
            let name = [relation, first, second];
            if self.open.as_ref().is_none_or(|open| open.name != name) {
                let rule = self.rule(relation);
                self.seen[rule] = true;
                let next = Open::new(name, rule, &self.rules[rule].grouping);
                complete.extend(self.open.replace(next).and_then(Open::complete));
            }
            let Some(open) = &mut self.open else {
                continue;
            };
            let value = Id::from_number(value);
            let place = place as usize;
            if place == 0 {
                let aggregates = &self.rules[open.rule].grouping.aggregates;
                let counts = open.values.iter_mut().zip(aggregates);
                counts
                    .filter(|(_, (_, input))| input.is_none())
                    .for_each(|(count, _)| count.count());
            } else if place <= open.keys.len() {
                open.keys[place - 1] = value;
            } else {
                let place = place - 1 - open.keys.len();
                match terms.get(&value) {
                    Some(term) => open.values[place].add(term, value),
                    None => open.values[place].count(),
                }
            }
        }
        Ok(complete)
    }
    fn rule(&self, relation: u64) -> usize {
        let place = |rule: &GroupingRule| rule.relation as u64 == relation;
        let found = self.rules.iter().position(place);
        found.expect("only these rules write rows")
    }
    /// Whether the text of the value is needed.
    fn reads(&self, row: &GroupedRow) -> bool {
        let grouping = &self.rules[self.rule(row[0])].grouping;
        let place = (row[3] as usize).checked_sub(1 + grouping.keys.len());
        place.is_some_and(|place| grouping.aggregates[place].0 != Aggregate::CountDistinct)
    }
    /// Give the new terms their place in the dictionary.
    async fn enter(&mut self, groups: Vec<Complete>) -> io::Result<Vec<GroupRow>> {
        let values = groups.iter().flat_map(|group| &group.values);
        let new = values.filter_map(|value| match value {
            Aggregated::New(term) => Some(term),
            Aggregated::Known(_) => None,
        });
        let mut new = self.calculator.enter(new).await?.into_iter();
        let groups = groups.into_iter().map(|group| {
            let values = group.values.into_iter().map(|value| match value {
                Aggregated::New(_) => new.next().expect("each new term has an identifier"),
                Aggregated::Known(term) => term,
            });
            GroupRow {
                rule: group.rule,
                values: group.keys.into_iter().chain(values).collect(),
            }
        });
        Ok(groups.collect())
    }
}
