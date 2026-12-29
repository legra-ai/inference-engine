//! Members of a class that are equal because they have the same key: `prp-key`.
use super::{
    super::{Env, key::Order},
    EdgeRow, Pairs,
    alike::Alike,
    candidates::{Candidates, EdgeSession},
    couples::Couples,
    facts::{self, Membership, Values},
};
use crate::{
    engine::id::Id,
    reasoning::{ListReader, SingleName, TripleCursor, TripleSource},
};
use sort_governor::{ColumnRun, ColumnSession};
use std::io;

/// The fact that a class has a key, and the properties of the key.
pub(super) struct KeyAxiom {
    pub fact: [Id; 3],
    // bounded: as `ListReader` limits them.
    pub properties: Vec<Id>,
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
///
/// Members that share several values of a property are together in several groups after it.
/// So when a key has many more rows than before, only one of its groups with the same members
/// goes on ([`Alike`]). If it then still has more rows than its members make couples, the
/// couples are compared instead ([`Couples`]). So the rows of a key are limited by the square
/// of the number of its members, whatever the number of its properties is. Each key is
/// looked at alone, so the other keys of its batch do not matter.
pub(super) struct Keys<'a> {
    facts: &'a Candidates,
    // bounded: keys with about BATCH properties.
    batch: Vec<KeyAxiom>,
    /// Properties in the batch.
    properties: usize,
    /// Rows that are few, whatever they are for.
    few: u64,
    /// Rows of a key for which couples are not worth it.
    least: u64,
    /// Rows that were sorted so far.
    #[cfg(test)]
    pub work: u64,
    #[cfg(test)]
    pub most_work: u64,
    /// Keys whose members were compared as couples.
    #[cfg(test)]
    pub changed: usize,
}
/// The place of a key in the batch, a member and its group.
pub(super) type Members = ColumnRun<[u64; 3], 3, Env>;
/// The place of a key in the batch, and a value of its first property.
type Touching = ColumnSession<[u64; 2], 2, Env>;
/// The place of a key in the batch, a group, a value and a member.
type Divided = ColumnRun<[u64; 4], 4, Env>;

impl<'a> Keys<'a> {
    const BATCH: usize = 1 << 14;
    /// How many times as many rows are many more.
    const GROWTH: u64 = 4;

    pub const fn new(facts: &'a Candidates) -> Self {
        Self {
            facts,
            batch: Vec::new(),
            properties: 0,
            few: 1 << 12,
            least: 1 << 16,
            #[cfg(test)]
            work: 0,
            #[cfg(test)]
            most_work: u64::MAX,
            #[cfg(test)]
            changed: 0,
        }
    }
    /// Look for groups that add nothing, and compare couples of members, also if there are only
    /// so many rows.
    #[cfg(test)]
    pub const fn with_few(mut self, rows: u64, least: u64) -> Self {
        self.few = rows;
        self.least = least;
        self
    }
    /// A pair for each further member of a group with the smallest one, and whether there
    /// is any.
    pub async fn find(&mut self, edges: &mut EdgeSession) -> io::Result<bool> {
        let facts = self.facts;
        let names = &facts.vocabulary.single;
        let schema = [SingleName::HasKey, SingleName::First, SingleName::Rest];
        let new = schema.iter().any(|name| facts.may_add(&[names[*name]]));
        let mut lists = ListReader::new(facts, facts.vocabulary.of_lists());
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
        Ok(lists.properties(head).await?)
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
        // How many rows are many for each key. The first property has no limit, since it takes
        // at most a row for each fact.
        // bounded: one for each key of the batch.
        let mut many = vec![u64::MAX; batch.len()];
        while groups.rows() > 0 {
            let divided = self.divide(&groups, &batch, place).await?;
            #[cfg(test)]
            {
                self.work += divided.rows();
                assert!(self.work <= self.most_work, "{} rows", self.work);
            }
            place += 1;
            let any;
            let rows;
            (groups, rows, any) = self.compare(&divided, &batch, place, edges).await?;
            found |= any;
            // bounded: at most one for each key of the batch.
            let mut grown = Vec::new();
            for (key, (rows, many)) in rows.into_iter().zip(&mut many).enumerate() {
                if *many == u64::MAX {
                    *many = self.many(rows);
                } else if rows > *many {
                    grown.push(key as u64);
                }
            }
            if !grown.is_empty() {
                let any;
                (groups, any) = self
                    .fewer(&groups, &grown, &batch, &mut many, edges)
                    .await?;
                found |= any;
            }
        }
        Ok(found)
    }
    /// So many rows are many more than these.
    fn many(&self, rows: u64) -> u64 {
        rows.max(self.few).saturating_mul(Self::GROWTH)
    }
    /// The same groups without those of some keys that add nothing, and without the keys that
    /// were finished in another way. Also whether these have a pair.
    async fn fewer(
        &mut self,
        groups: &Members,
        grown: &[u64],
        batch: &[KeyAxiom],
        many: &mut [u64],
        edges: &mut EdgeSession,
    ) -> io::Result<(Members, bool)> {
        let env = self.facts.env();
        let [groups, others] = self.apart(groups, grown).await?;
        let groups = Alike { env }.merged(&groups).await?;
        // bounded: at most one for each key of the batch.
        let mut finished = Vec::new();
        for count in Couples::counts(&groups).await? {
            many[count.key as usize] = self.many(count.rows);
            if count.has_fewer_couples(self.least) {
                finished.push(count.key);
            }
        }
        let mut found = false;
        for place in &finished {
            let mut couples = Couples::new(self.facts);
            let key = (*place, &batch[*place as usize]);
            found |= couples.find(&groups, key, edges).await?;
            #[cfg(test)]
            {
                self.work += couples.work;
                self.changed += 1;
            }
        }
        let [_, groups] = self.apart(&groups, &finished).await?;
        let mut kept = env.sort();
        kept.push_run(groups);
        kept.push_run(others);
        Ok((kept.finish().await?, found))
    }
    /// The groups of some keys, and those of the others.
    async fn apart(&self, groups: &Members, keys: &[u64]) -> io::Result<[Members; 2]> {
        let env = self.facts.env();
        let [mut some, mut others] = [env.sort(), env.sort()];
        let mut rows = groups.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                match keys.binary_search(&rows[0][0]) {
                    Ok(_) => some.extend(rows).await?,
                    Err(_) => others.extend(rows).await?,
                }
            }
        }
        Ok([some.finish().await?, others.finish().await?])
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
    /// they have several members, and it is counted how many rows each key has.
    async fn compare(
        &self,
        divided: &Divided,
        batch: &[KeyAxiom],
        done: usize,
        edges: &mut EdgeSession,
    ) -> io::Result<(Members, Vec<u64>, bool)> {
        // bounded: one for each key of the batch.
        let mut count = vec![0; batch.len()];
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
            for rows in members.chunk_by(|a: &[u64; 3], b| a[0] == b[0]) {
                count[rows[0][0] as usize] += rows.len() as u64;
            }
            edges.extend(&pairs).await?;
            groups.extend(&members).await?;
        }
        Ok((groups.finish().await?, count, found))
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
