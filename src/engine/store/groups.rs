//! The groups that rules calculate, and the check that they are still right in the end.
use super::{
    Env,
    absent::Batches,
    derive::{
        Derivation, Event, Folding, GroupedRows, GroupingRule, Reading, Reservations, UsedRow,
    },
    graph::{AsView, Graph},
    relation::Relation,
    run::{KeySession, Keys},
    structures::Column,
};
use crate::{
    engine::id::Id,
    reasoning::{
        NegationCheck, OverturnedNegation, OverturnedPart, Premises,
        program::{self, Rule, Slot},
    },
};
use sort_governor::{ColumnRun, ColumnSession};
use std::io;

type Used = ColumnRun<UsedRow, 5, Env>;

impl Graph {
    /// Calculate the groups of some rules from the rows that a round left for them.
    pub(super) async fn group(
        &mut self,
        rules: Vec<GroupingRule>,
        rows: Option<&GroupedRows>,
    ) -> io::Result<()> {
        let env = self.env().clone();
        self.forget_rows(rules.iter().map(|rule| rule.relation))
            .await?;
        let known = rules.clone();
        let mut folding = self.folding(rules, rows).await?;
        let mut keys: KeySession = env.sort();
        let mut used: ColumnSession<UsedRow, 5, Env> = env.sort_few();
        loop {
            let groups = folding.next().await?;
            if groups.is_empty() {
                break;
            }
            // bounded: the values of a bounded number of groups, as `kept`.
            let mut rows = Vec::new();
            let mut kept = Vec::new();
            for group in &groups {
                let GroupingRule { relation, grouping } = &known[group.rule];
                rows.extend(Column::rows(*relation, self.groups, &group.values)?);
                self.groups += 1;
                if let Some(number) = grouping.watched {
                    env.tuples.kept(number, &group.values, &mut kept);
                }
            }
            keys.extend(&rows).await?;
            used.extend(&kept).await?;
        }
        let keys: Keys = keys.finish().await?;
        let structures = self.structures.get_or_insert_default();
        structures.push(&env, keys).await?;
        self.used.push(&env, used.finish().await?).await
    }
    /// Take away what some relations have, which came from fewer facts.
    pub(super) async fn forget_rows(
        &mut self,
        relations: impl Iterator<Item = usize> + Clone,
    ) -> io::Result<()> {
        let env = self.env().clone();
        let Some(structures) = &mut self.structures else {
            return Ok(());
        };
        let mut old: KeySession = env.sort();
        for (_, keys) in structures.runs() {
            for relation in relations.clone() {
                let mut rows = keys.range(Column::all(relation));
                while let Some(rows) = rows.next().await? {
                    old.extend(rows).await?;
                }
            }
        }
        structures.remove(&env, &old.finish().await?).await
    }
    async fn folding(
        &mut self,
        rules: Vec<GroupingRule>,
        rows: Option<&GroupedRows>,
    ) -> io::Result<Folding> {
        let view = self.current();
        let calculating = self.calculating_always(&view).await?;
        Ok(Folding::new(rules, rows, calculating, self.env()))
    }
    /// The first rule that used a group which is another one with all facts.
    pub(super) async fn find_changed_group<P: AsView>(
        &mut self,
        check: &NegationCheck<'_, P>,
    ) -> io::Result<Option<OverturnedNegation<Id>>> {
        // bounded: the rules of one finite program.
        let mut rules: Vec<_> = check.rules.rules().cloned().collect();
        rules.retain(|rule| rule.grouping.as_ref().is_some_and(|g| g.watched.is_some()));
        for grouping in GroupingRule::each(&rules) {
            let of_relation = |rule: &&Rule<Id>| {
                rule.head.relation == program::Relation::Group(grouping.relation)
            };
            let rules: Vec<_> = rules.iter().filter(of_relation).cloned().collect();
            let before = self.groups_before(&grouping).await?;
            let now = self.groups_now(&rules, &grouping, check).await?;
            let Some(values) = Self::difference(&before, &now, grouping.grouping.width()).await?
            else {
                continue;
            };
            let facts = self.facts_of_group(&rules, &values, check).await?;
            return Ok(Some(OverturnedNegation {
                rule: rules[0].id,
                part: OverturnedPart::Group,
                facts,
            }));
        }
        Ok(None)
    }
    /// The groups that the rules used, with the names that their terms have now.
    async fn groups_before(&mut self, rule: &GroupingRule) -> io::Result<Used> {
        let env = self.env().clone();
        let mut renamed: ColumnSession<UsedRow, 5, Env> = env.sort_few();
        let width = rule.grouping.width();
        let number = rule.grouping.watched.unwrap_or_default();
        let limit = Relation::waiting_limit(&env);
        if let Some(used) = self.used.single(&env).await?.cloned() {
            let mut batches = Batches::new(&used, number, width, limit);
            while let Some(mut batch) = batches.next().await? {
                if let Some(classes) = self.classes_mut() {
                    classes.rename_all(&mut batch.values).await?;
                }
                // bounded: the values of one batch, as `kept`.
                let values: Vec<_> = batch.values.iter().copied().map(Id::from_number).collect();
                let mut kept = Vec::new();
                for place in 0..batch.uses {
                    let values = &values[place * width..][..width];
                    env.tuples.kept(number, values, &mut kept);
                }
                renamed.extend(&kept).await?;
            }
        }
        Ok(renamed.finish().await?)
    }
    /// The groups that the rules of one relation have with all facts.
    async fn groups_now<P: AsView>(
        &mut self,
        rules: &[Rule<Id>],
        grouping: &GroupingRule,
        check: &NegationCheck<'_, P>,
    ) -> io::Result<Used> {
        let env = self.env().clone();
        let number = grouping.grouping.watched.unwrap_or_default();
        let reading = Reading {
            own: self.own.runs().map(|(_, keys)| keys).collect(),
            calculating: self.calculating(rules, check.view.as_view()).await?,
            ..Reading::of(rules, check.view.as_view(), None)
        };
        let reservations = Reservations {
            hidden: check.hidden.clone(),
            review: None,
            reports: false,
            counts: false,
        };
        let mut derivation = Derivation::start(&env, reading, reservations).await?;
        let found = loop {
            if let Event::Done(found) = derivation.next().await? {
                break found;
            }
        };
        let rows = found.aside.map(|aside| aside.grouped);
        let mut folding = self.folding(vec![grouping.clone()], rows.as_ref()).await?;
        let mut groups: ColumnSession<UsedRow, 5, Env> = env.sort_few();
        loop {
            let found = folding.next().await?;
            if found.is_empty() {
                return Ok(groups.finish().await?);
            }
            // bounded: the values of a bounded number of groups.
            let mut kept = Vec::new();
            for group in &found {
                env.tuples.kept(number, &group.values, &mut kept);
            }
            groups.extend(&kept).await?;
        }
    }
    /// The values of the first group that only one of the two has.
    async fn difference(one: &Used, other: &Used, width: usize) -> io::Result<Option<Vec<Id>>> {
        let (mut left, mut right) = (one.cursor(), other.cursor());
        let (row, run) = loop {
            let (a, b) = (left.fill().await?, right.fill().await?);
            let (a, b) = match (a, b) {
                (None, None) => return Ok(None),
                (Some(a), None) => break (a[0], one),
                (None, Some(b)) => break (b[0], other),
                (Some(a), Some(b)) => (a, b),
            };
            let mut pairs = a.iter().zip(b);
            if let Some((a, b)) = pairs.find(|(a, b)| a != b) {
                break if a < b { (*a, one) } else { (*b, other) };
            }
            let same = a.len().min(b.len());
            left.consume(same);
            right.consume(same);
        };
        let [number, first, second, ..] = row;
        let end = [number, first, second, u64::MAX, u64::MAX];
        let rows = run.range([number, first, second, 0, 0]..=end);
        let mut batches = Batches::over(rows, width, width.max(1));
        let batch = batches.next().await?;
        let values = batch.map_or_else(Vec::new, |batch| batch.values);
        Ok(Some(values.into_iter().map(Id::from_number).collect()))
    }
    /// The facts of one solution in a group.
    async fn facts_of_group<P: AsView>(
        &mut self,
        rules: &[Rule<Id>],
        values: &[Id],
        check: &NegationCheck<'_, P>,
    ) -> io::Result<Premises<Id>> {
        // bounded: the columns of one relation.
        let row: Vec<_> = values.iter().copied().map(Slot::Constant).collect();
        for rule in rules {
            if let Some(facts) = self.facts_for(rule, &row, check).await? {
                return Ok(facts);
            }
        }
        Ok(Premises::new(Vec::new()))
    }
}
