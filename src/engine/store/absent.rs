//! Finds a `NOT` that a rule used and that is false in the end.
//!
//! A rule file that runs with other rules can use that a fact is absent before one of those
//! rules derives it. Each round leaves the values for which it did so. This looks once at
//! the end whether one of the facts is there. By then terms can have become equal, so it asks
//! for the representatives of the values.
use super::{
    Env,
    derive::{Derivation, Reading, UsedRow},
    graph::{AsView, Graph},
    key::{Key, Order},
    relation::{Relation, View},
    run::Keys,
    service::Handle,
    tuples::TupleNames,
};
use crate::{
    engine::id::Id,
    reasoning::{
        NegationCheck, OverturnedNegation, OverturnedPart, Premises,
        program::{self, Atom, Negation, Rule, Slot},
    },
};
use sort_governor::{ColumnCursor, ColumnRun};
use std::io;

/// Values that a negation was used with, some at a time.
pub(super) struct Batches {
    rows: ColumnCursor<UsedRow, 5, Env>,
    /// How many values belong together.
    width: usize,
    /// How many rows they take.
    each: usize,
    /// How many to have in memory.
    limit: usize,
}
/// The values of some uses, one after the other.
pub(super) struct Batch {
    pub uses: usize,
    // bounded: `Batches::limit` times the variables of one negation.
    pub values: Vec<u64>,
}
impl Batches {
    /// Those with a number, of about `limit` rows at a time.
    pub fn new(
        used: &ColumnRun<UsedRow, 5, Env>,
        number: usize,
        width: usize,
        limit: usize,
    ) -> Self {
        let start = |number: usize| [number as u64, 0, 0, 0, 0];
        Self::over(used.range(start(number)..start(number + 1)), width, limit)
    }
    pub fn over(rows: ColumnCursor<UsedRow, 5, Env>, width: usize, limit: usize) -> Self {
        Self {
            rows,
            width,
            each: if width > TupleNames::PLAIN { width } else { 1 },
            limit: (limit / width.max(1)).max(1),
        }
    }
    pub async fn next(&mut self) -> io::Result<Option<Batch>> {
        let mut values = Vec::new();
        let mut taken = 0;
        while taken < self.limit * self.each {
            let Some(rows) = self.rows.fill().await? else {
                break;
            };
            let count = rows.len().min(self.limit * self.each - taken);
            for row in &rows[..count] {
                if self.width > TupleNames::PLAIN {
                    values.push(row[4]);
                } else {
                    values.extend_from_slice(&row[1..=self.width]);
                }
            }
            self.rows.consume(count);
            taken += count;
        }
        Ok((taken > 0).then_some(Batch {
            uses: taken / self.each,
            values,
        }))
    }
}

/// A negation with its rule.
struct Watched<'a> {
    rule: &'a Rule<Id>,
    negation: &'a Negation<Id>,
    number: usize,
}
impl<'a> Watched<'a> {
    fn of(rules: impl Iterator<Item = &'a Rule<Id>>) -> Vec<Self> {
        let all = rules.flat_map(|rule| {
            let negations = rule.negations.iter();
            negations.filter_map(move |negation| {
                Some(Self {
                    rule,
                    negation,
                    number: negation.watched?,
                })
            })
        });
        // bounded: the negated premises of one finite program.
        let mut all: Vec<_> = all.collect();
        all.sort_unstable_by_key(|watched| watched.number);
        all
    }
    fn atom(&self) -> &Atom<Id> {
        &self.negation.atom
    }
    /// The atom as it is for some values.
    fn with(&self, bindings: &[Id]) -> Vec<Slot<Id>> {
        let slots = self.atom().slots.iter();
        slots
            .map(|slot| Slot::Constant(slot.value(bindings)))
            .collect()
    }
}

impl Graph {
    /// The first negation of the program that a fact makes false, for the smallest values, or
    /// the first group that is another one now.
    pub async fn find_overturned<P: AsView>(
        &mut self,
        check: &NegationCheck<'_, P>,
    ) -> io::Result<Option<OverturnedNegation<Id>>> {
        // bounded: the rules of one finite program.
        let definitions: Vec<_> = check.rules.rules().cloned().collect();
        for watched in Watched::of(check.rules.rules()) {
            let Some(bindings) = self.overturned_values(&watched, check).await? else {
                continue;
            };
            let row = watched.with(&bindings);
            let facts = match watched.atom().relation {
                program::Relation::Own(_) => {
                    let definition = definitions
                        .iter()
                        .find(|rule| rule.head.relation == watched.atom().relation);
                    let definition =
                        definition.expect("a program has the rules for its own relations");
                    self.facts_for(definition, &row, check).await?
                }
                _ => {
                    let fact = watched
                        .atom()
                        .slots
                        .iter()
                        .map(|slot| slot.value(&bindings));
                    let fact: Vec<_> = fact.collect();
                    let fact = fact.try_into().expect("a triple has three terms");
                    Some(Premises::new(vec![fact]))
                }
            };
            let facts =
                facts.ok_or_else(|| io::Error::other("a row of a NOT has no facts behind it"))?;
            return Ok(Some(OverturnedNegation {
                rule: watched.rule.id,
                part: OverturnedPart::Not,
                facts,
            }));
        }
        self.find_changed_group(check).await
    }
    /// The smallest values for which the negated premise holds now.
    async fn overturned_values<P: AsView>(
        &mut self,
        watched: &Watched<'_>,
        check: &NegationCheck<'_, P>,
    ) -> io::Result<Option<Vec<Id>>> {
        let env = self.env().clone();
        let Some(used) = self.used.single(&env).await?.cloned() else {
            return Ok(None);
        };
        let atom = watched.atom();
        let runs: Vec<Keys> = match atom.relation {
            program::Relation::Own(_) => self.own.runs().map(|(_, keys)| keys).collect(),
            program::Relation::Input => {
                let input = check.view.as_view().input();
                let runs = input.into_iter().flat_map(View::runs);
                runs.map(|run| run.keys.clone()).collect()
            }
            _ => {
                let runs = check.view.as_view().runs();
                runs.iter().map(|run| run.keys.clone()).collect()
            }
        };
        let variables = atom.variables();
        let width = variables.len();
        let limit = Relation::waiting_limit(&env);
        let mut batches = Batches::new(&used, watched.number, width, limit);
        let mut least: Option<Vec<u64>> = None;
        let bindings = |values: &[u64]| {
            let mut bindings = vec![Id::MIN; watched.rule.variables];
            for (variable, value) in variables.iter().zip(values) {
                bindings[*variable] = Id::from_number(*value);
            }
            bindings
        };
        while let Some(Batch { uses, mut values }) = batches.next().await? {
            if let Some(classes) = self.classes_mut() {
                classes.rename_all(&mut values).await?;
            }
            // bounded: one for each use in the batch.
            let mut sought: Vec<(Key, usize)> = (0..uses)
                .map(|place| {
                    let values = &values[place * width..][..width];
                    (atom.sought(&env.tuples, &bindings(values)), place)
                })
                .collect();
            if atom.relation.has_facts() {
                sought.retain(|(key, _)| {
                    let fact = key.triple(Order::Pos);
                    !check.hidden.contains(&fact) && (!watched.rule.only_rdf || Id::are_rdf(&fact))
                });
            }
            sought.sort_unstable();
            for keys in &runs {
                let mut rows = keys.cursor();
                for (key, place) in &sought {
                    let Some(found) = rows.seek(key).await? else {
                        break;
                    };
                    if found[0] != *key {
                        continue;
                    }
                    let values = &values[place * width..][..width];
                    if least.as_ref().is_none_or(|least| values < least.as_slice()) {
                        least = Some(values.to_vec());
                    }
                }
            }
        }
        Ok(least.map(|values| bindings(&values)))
    }
    /// The facts of one match of a rule for a relation of the program, with these values.
    pub(super) async fn facts_for<P: AsView>(
        &mut self,
        definition: &Rule<Id>,
        row: &[Slot<Id>],
        check: &NegationCheck<'_, P>,
    ) -> io::Result<Option<Premises<Id>>> {
        let mut rule = definition.for_row(row, 0);
        // Only its premises matter.
        rule.grouping = None;
        rule.head = Atom {
            relation: program::Relation::Violation,
            slots: vec![Slot::Constant(Id::MIN); 3],
        };
        let rules = [rule];
        let reading = Reading {
            calculating: self.calculating(&rules, check.view.as_view()).await?,
            ..Reading::of(&rules, check.view.as_view(), None)
        };
        Derivation::first(self.env(), reading, check.hidden.clone()).await
    }
}
impl Handle {
    /// Keep what ends the run, for its message.
    pub fn keep_overturned(&self, negation: OverturnedNegation<Id>) {
        // The run ends at the first one.
        let _ = self.0.overturned.set(negation);
    }
    pub fn overturned(&self) -> Option<&OverturnedNegation<Id>> {
        self.0.overturned.get()
    }
}
