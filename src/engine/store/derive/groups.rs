//! `GROUP`: puts the matches of a rule in groups, and calculates a row for each group.
//!
//! Every worker writes some rows for each match: which group and which solution it is, and the
//! values that the aggregates read. All rows are sorted by group, so one pass over them has one
//! group at a time, however many matches there are. The workers divide this pass. What two of them
//! have for one group can be put together, in any order.
use super::{
    super::{Env, tasks::Tasks, tuples::TupleNames},
    calculate::{Calculating, Calculator, Terms},
    table::Table,
};
use crate::{
    engine::id::Id,
    expressions::{Accumulator, Aggregate, Aggregated},
    reasoning::program::{Grouping, Relation, Rule},
};
use sort_governor::{ColumnCursor, ColumnRun};
use std::{io, ops::Bound, sync::Arc};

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
    /// One for each relation. Several rules can put their matches into the same groups.
    pub fn each(rules: &[Rule<Id>]) -> Vec<Self> {
        // bounded: the rules of one finite program.
        let mut each: Vec<Self> = Vec::new();
        for rule in rules.iter().filter_map(Self::of) {
            if !each.iter().any(|known| known.relation == rule.relation) {
                each.push(rule);
            }
        }
        each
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
/// A group of which some rows were read.
struct Open {
    /// The relation and the name of the keys.
    name: [u64; 3],
    rule: usize,
    /// The smallest identifier, which is no term, stands for a key that was not read yet.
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
    /// Take in one row. `terms` has the values that an aggregate reads.
    fn add(&mut self, grouping: &Grouping, [.., place, value, _, _]: GroupedRow, terms: &Terms) {
        let value = Id::from_number(value);
        let place = place as usize;
        if place == 0 {
            let counts = self.values.iter_mut().zip(&grouping.aggregates);
            counts
                .filter(|(_, (_, input))| input.is_none())
                .for_each(|(count, _)| count.count());
        } else if place <= self.keys.len() {
            self.keys[place - 1] = value;
        } else {
            let values = &mut self.values[place - 1 - self.keys.len()];
            match terms.get(&value) {
                Some(term) => values.add(term, value),
                None => values.count(),
            }
        }
    }
    /// Take in the other rows of the same group.
    fn merge(&mut self, other: Self) {
        for (key, other) in self.keys.iter_mut().zip(other.keys) {
            *key = (*key).max(other);
        }
        for (value, other) in self.values.iter_mut().zip(other.values) {
            value.merge(other);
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
/// The groups of some rows that follow each other. The first and the last group can go on in
/// the rows before and after.
struct Part {
    first: Option<Open>,
    between: Vec<GroupRow>,
    /// `None` if there is only one group.
    last: Option<Open>,
    /// Which rules have a group here.
    seen: Vec<bool>,
}
/// Reads the rows of groups for one worker.
struct Folder {
    rules: Arc<[GroupingRule]>,
    calculator: Calculator,
    /// How many rows to have in memory.
    limit: usize,
}
impl Folder {
    async fn fold(mut self, mut rows: ColumnCursor<GroupedRow, 7, Env>) -> io::Result<Part> {
        let mut part = Part {
            first: None,
            between: Vec::new(),
            last: None,
            seen: vec![false; self.rules.len()],
        };
        loop {
            // bounded: `Self::limit` rows.
            let mut read: Vec<GroupedRow> = Vec::new();
            if let Some(known) = rows.fill().await? {
                let count = known.len().min(self.limit);
                read.extend(&known[..count]);
                rows.consume(count);
            }
            if read.is_empty() {
                return Ok(part);
            }
            let wanted = read.iter().filter(|row| self.reads(row));
            let mut wanted: Vec<_> = wanted.map(|row| Id::from_number(row[4])).collect();
            wanted.sort_unstable();
            wanted.dedup();
            let terms = self.calculator.terms(wanted).await?;
            let mut complete = Vec::new();
            for row in read {
                let [relation, first, second, ..] = row;
                let name = [relation, first, second];
                let rule = self.rule(relation);
                let grouping = &self.rules[rule].grouping;
                let open = part.last.as_ref().or(part.first.as_ref());
                if open.is_none_or(|open| open.name != name) {
                    part.seen[rule] = true;
                    let next = Open::new(name, rule, grouping);
                    if part.first.is_none() {
                        part.first = Some(next);
                    } else {
                        complete.extend(part.last.replace(next).and_then(Open::complete));
                    }
                }
                if let Some(open) = part.last.as_mut().or(part.first.as_mut()) {
                    open.add(grouping, row, &terms);
                }
            }
            part.between
                .extend(self.calculator.enter_groups(complete).await?);
        }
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
}
impl Calculator {
    /// Give the new terms of some groups their place in the dictionary.
    async fn enter_groups(&self, groups: Vec<Complete>) -> io::Result<Vec<GroupRow>> {
        let values = groups.iter().flat_map(|group| &group.values);
        let new = values.filter_map(|value| match value {
            Aggregated::New(term) => Some(term),
            Aggregated::Known(_) => None,
        });
        let mut new = self.enter_calculated(new).await?.into_iter();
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

/// Calculates the groups, some at a time. The workers each read a part of the rows.
pub(in crate::engine::store) struct Folding {
    // bounded: the rules of one finite program.
    rules: Arc<[GroupingRule]>,
    /// Whether a rule has a group.
    seen: Vec<bool>,
    rows: Option<GroupedRows>,
    // bounded: at most one for each block of the rows, as these themselves have.
    parts: std::vec::IntoIter<Range>,
    calculating: Calculating,
    /// The last group so far, which can go on.
    open: Option<Open>,
    workers: usize,
    limit: usize,
    is_over: bool,
}
type Range = (Bound<GroupedRow>, Bound<GroupedRow>);
impl Folding {
    pub fn new(
        rules: Vec<GroupingRule>,
        rows: Option<&GroupedRows>,
        calculating: Calculating,
        env: &Env,
    ) -> Self {
        /// How often a worker reads texts for one part.
        const READS: usize = 8;
        let limit = env.budget.texts();
        let parts = rows.map(|rows| rows.split(.., (READS * limit) as u64));
        Self {
            seen: vec![false; rules.len()],
            rules: rules.into(),
            rows: rows.cloned(),
            parts: parts.unwrap_or_default().into_iter(),
            calculating,
            open: None,
            workers: env.budget.workers(),
            limit,
            is_over: false,
        }
    }
    /// The next groups. There is none only at the end.
    pub async fn next(&mut self) -> io::Result<Vec<GroupRow>> {
        while !self.is_over {
            let groups = self.read().await?;
            if !groups.is_empty() {
                return Ok(groups);
            }
        }
        Ok(Vec::new())
    }
    async fn read(&mut self) -> io::Result<Vec<GroupRow>> {
        let calculator = Calculator::new(&self.calculating);
        let mut complete = Vec::new();
        // bounded: two parts for each worker.
        let mut parts = self.next_parts().await?;
        if parts.is_empty() {
            self.is_over = true;
            complete.extend(self.open.take().and_then(Open::complete));
            for (place, GroupingRule { grouping, .. }) in self.rules.iter().enumerate() {
                if !self.seen[place] && grouping.is_always_there {
                    complete.extend(Open::new([0; 3], place, grouping).complete());
                }
            }
            return calculator.enter_groups(complete).await;
        }
        let mut groups = Vec::new();
        parts.sort_unstable_by_key(|(place, _)| *place);
        for (_, part) in parts {
            for (seen, here) in self.seen.iter_mut().zip(&part.seen) {
                *seen |= here;
            }
            groups.extend(part.between);
            for next in [part.first, part.last].into_iter().flatten() {
                match &mut self.open {
                    Some(open) if open.name == next.name => open.merge(next),
                    open => complete.extend(open.replace(next).and_then(Open::complete)),
                }
            }
        }
        groups.extend(calculator.enter_groups(complete).await?);
        Ok(groups)
    }
    /// Some parts, each with its place among them.
    async fn next_parts(&mut self) -> io::Result<Vec<(usize, Part)>> {
        let Some(rows) = &self.rows else {
            return Ok(Vec::new());
        };
        let ranges = self.parts.by_ref().take(2 * self.workers).enumerate();
        let mut tasks = Tasks::new(self.workers, ranges, |(place, range)| {
            let folder = Folder {
                rules: self.rules.clone(),
                calculator: Calculator::new(&self.calculating),
                limit: self.limit,
            };
            let rows = rows.range(range);
            async move { Ok((place, folder.fold(rows).await?)) }
        });
        let mut parts = Vec::new();
        while let Some(part) = tasks.next().await? {
            parts.push(part);
        }
        Ok(parts)
    }
}
