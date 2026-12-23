//! Members of a class that are equal because they have the same key: `prp-key`.
use super::{
    super::{Env, key::Order},
    EdgeRow, Pairs,
    candidates::{Candidates, EdgeSession},
    facts::{self, Membership, Values},
};
use crate::{
    cli::id::Id,
    reasoning::{ListReader, ReasoningError, SingleName, TripleCursor, TripleSource},
};
use sort_governor::{ColumnRun, ColumnSession};
use std::io;

/// The fact that a class has a key, and the properties of the key.
struct KeyAxiom {
    fact: [Id; 3],
    // bounded: as `ListReader` limits them.
    properties: Vec<Id>,
    /// Whether all members are compared, or only what changed.
    whole: bool,
}
/// Finds equal members.
///
/// The members of a class are one group at first. Each property of the key divides the
/// groups by its values, and a member with several values is in several of the new groups.
/// A group of one is left out at once. Those that share a group after the last property
/// have the same values for all of them. Many keys are done together, since a sort has a
/// cost of its own.
pub(super) struct Keys<'a> {
    facts: &'a Candidates,
    // bounded: keys with about BATCH properties.
    batch: Vec<KeyAxiom>,
    /// Properties in the batch.
    properties: usize,
}
/// The place of a key in the batch, a member and its group.
type Members = ColumnRun<[u64; 3], 3, Env>;
/// The place of a key in the batch, and a value of its first property.
type Touching = ColumnSession<[u64; 2], 2, Env>;
/// The place of a key in the batch, a group, a value and a member.
type Divided = ColumnRun<[u64; 4], 4, Env>;

impl<'a> Keys<'a> {
    const BATCH: usize = 1 << 14;

    pub const fn new(facts: &'a Candidates) -> Self {
        Self {
            facts,
            batch: Vec::new(),
            properties: 0,
        }
    }
    /// A pair for each further member of a group with the smallest one, and whether there
    /// is any.
    pub async fn find(mut self, edges: &mut EdgeSession) -> io::Result<bool> {
        let facts = self.facts;
        let names = &facts.vocabulary.single;
        let schema = [SingleName::HasKey, SingleName::First, SingleName::Rest];
        let new = schema.iter().any(|name| facts.may_add(&[names[*name]]));
        let mut lists = ListReader::new(facts, &facts.vocabulary);
        let pattern = [None, Some(names[SingleName::HasKey]), None];
        let mut axioms = facts.scan(pattern).await?;
        let mut found = false;
        while let Some(fact) = axioms.next().await? {
            // A malformed list has no members here. The run reports it at its end.
            let Some(properties) = Self::read(&mut lists, &fact[2]).await? else {
                continue;
            };
            let key = KeyAxiom {
                fact,
                properties,
                whole: new,
            };
            if key.properties.is_empty() || !(new || self.may_have_changed(&key)) {
                continue;
            }
            self.properties += key.properties.len();
            self.batch.push(key);
            if self.properties >= Self::BATCH {
                found |= self.equate(edges).await?;
            }
        }
        Ok(found | self.equate(edges).await?)
    }
    async fn read(
        lists: &mut ListReader<'_, Candidates>,
        head: &Id,
    ) -> io::Result<Option<Vec<Id>>> {
        lists.properties(head).await.map_err(|error| match error {
            ReasoningError::Storage(error) => error,
            error => io::Error::other(error),
        })
    }
    fn may_have_changed(&self, key: &KeyAxiom) -> bool {
        let rdf_type = self.facts.vocabulary.rdf_type;
        self.facts.may_add(&[rdf_type, key.fact[0]])
            || key.properties.iter().any(|p| self.facts.may_add(&[*p]))
    }
    /// Finish the batch.
    async fn equate(&mut self, edges: &mut EdgeSession) -> io::Result<bool> {
        let batch = std::mem::take(&mut self.batch);
        self.properties = 0;
        let mut found = false;
        let mut place = 0;
        let mut groups = self.everyone(&batch).await?;
        while groups.rows() > 0 {
            let divided = self.divide(&groups, &batch, place).await?;
            place += 1;
            let any;
            (groups, any) = self.compare(&divided, &batch, place, edges).await?;
            found |= any;
        }
        Ok(found)
    }
    /// Each member of the class of each key that has to be compared, in the group 0. Some
    /// others can be among them.
    async fn everyone(&self, batch: &[KeyAxiom]) -> io::Result<Members> {
        let mut all = self.facts.env().sort();
        let mut touched = self.facts.env().sort_few();
        // bounded: one block of rows.
        let mut some = Vec::new();
        for (place, key) in batch.iter().enumerate() {
            let class = key.fact[0];
            if key.whole {
                let mut members = facts::Members::all(self.facts, class);
                while members.next(&mut some).await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = some.iter().map(|m| [place as u64, *m, 0]).collect();
                    all.extend(&rows).await?;
                }
            } else {
                self.touch(place, key, &mut touched).await?;
            }
        }
        self.sharing(&touched.finish().await?, batch, &mut all)
            .await?;
        Ok(all.finish().await?)
    }
    /// Collect the values that the changed members have for the first property.
    async fn touch(&self, place: usize, key: &KeyAxiom, touched: &mut Touching) -> io::Result<()> {
        let mut members = facts::Members::changed(self.facts, key.fact[0], &key.properties);
        let mut values = Values::open(self.facts, key.properties[0], Order::Pso).await?;
        // bounded: one block of rows each.
        let (mut some, mut found) = (Vec::new(), Vec::new());
        while members.next(&mut some).await? {
            for member in &some {
                values.turn_to(*member);
                while values.next(&mut found).await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = found.iter().map(|v| [place as u64, *v]).collect();
                    touched.extend(&rows).await?;
                }
            }
        }
        Ok(())
    }
    /// Collect everyone with one of the values. Only they can be equal to a changed
    /// member, and they are the whole of each group with one.
    async fn sharing(
        &self,
        touched: &Pairs,
        batch: &[KeyAxiom],
        all: &mut ColumnSession<[u64; 3], 3, Env>,
    ) -> io::Result<()> {
        let mut subjects: Option<(u64, Values)> = None;
        // bounded: one block of rows.
        let mut some = Vec::new();
        let mut rows = touched.cursor();
        while let Some(rows) = rows.next().await? {
            for [place, value] in rows {
                if subjects.as_ref().is_none_or(|(known, _)| known != place) {
                    let property = batch[*place as usize].properties[0];
                    let values = Values::open(self.facts, property, Order::Pos).await?;
                    subjects = Some((*place, values));
                }
                let (_, subjects) = subjects.as_mut().expect("it was just opened");
                subjects.turn_to(*value);
                while subjects.next(&mut some).await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = some.iter().map(|m| [*place, *m, 0]).collect();
                    all.extend(&rows).await?;
                }
            }
        }
        Ok(())
    }
    /// Divide each group by the values of the property at a place in its key.
    async fn divide(
        &self,
        groups: &Members,
        batch: &[KeyAxiom],
        place: usize,
    ) -> io::Result<Divided> {
        let mut divided: ColumnSession<[u64; 4], 4, Env> = self.facts.env().sort();
        let mut membership = Membership::new(self.facts);
        let mut values: Option<(u64, Values)> = None;
        // bounded: one block of rows.
        let mut found = Vec::new();
        let mut rows = groups.cursor();
        while let Some(rows) = rows.next().await? {
            for [key, member, group] in rows {
                let axiom = &batch[*key as usize];
                let class = axiom.fact[0].number();
                // Those that only share a value can be anything.
                if place == 0 && !axiom.whole && !membership.has(class, *member).await? {
                    continue;
                }
                if values.as_ref().is_none_or(|(known, _)| known != key) {
                    let property = axiom.properties[place];
                    let opened = Values::open(self.facts, property, Order::Pso).await?;
                    values = Some((*key, opened));
                }
                let (_, values) = values.as_mut().expect("it was just opened");
                values.turn_to(*member);
                while values.next(&mut found).await? {
                    let rows = found.iter().map(|value| [*key, *group, *value, *member]);
                    // bounded: one block of rows.
                    divided.extend(&rows.collect::<Vec<_>>()).await?;
                }
            }
        }
        Ok(divided.finish().await?)
    }
    /// A pair for each further member of a group with the smallest one if its key has only
    /// `done` properties, and whether there is any. The groups of longer keys are left if
    /// they have several members.
    async fn compare(
        &self,
        divided: &Divided,
        batch: &[KeyAxiom],
        done: usize,
        edges: &mut EdgeSession,
    ) -> io::Result<(Members, bool)> {
        let mut groups = self.facts.env().sort();
        let mut found = false;
        let mut group = Group::default();
        let mut rows = divided.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: at most two for each row of one block.
            let (mut pairs, mut members) = (Vec::<EdgeRow>::new(), Vec::new());
            for row in rows {
                let Some([first, member]) = group.pair(*row) else {
                    continue;
                };
                let axiom = &batch[row[0] as usize];
                if axiom.properties.len() == done {
                    let [class, has_key, list] = axiom.fact.map(Id::number);
                    pairs.push([first, member, has_key, list, class]);
                    continue;
                }
                if group.members == 2 {
                    members.push([row[0], first, group.number]);
                }
                members.push([row[0], member, group.number]);
            }
            found |= !pairs.is_empty();
            edges.extend(&pairs).await?;
            groups.extend(&members).await?;
        }
        Ok((groups.finish().await?, found))
    }
}
/// The group whose rows are being read.
#[derive(Default)]
struct Group {
    /// Its row with the smallest member.
    first: Option<[u64; 4]>,
    /// How many members it has so far.
    members: u64,
    /// Counts groups, from 1.
    number: u64,
}
impl Group {
    /// The smallest member and this one, if this is a further one.
    fn pair(&mut self, row: [u64; 4]) -> Option<[u64; 2]> {
        match self.first {
            Some(first) if first[..3] == row[..3] => {
                self.members += 1;
                Some([first[3], row[3]])
            }
            _ => {
                self.first = Some(row);
                self.members = 1;
                self.number += 1;
                None
            }
        }
    }
}
