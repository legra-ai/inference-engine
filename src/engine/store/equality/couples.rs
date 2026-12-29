//! Members of a key by twos, when there are fewer of these than groups.
use super::{
    super::{Env, key::Order},
    Pairs,
    candidates::{Candidates, EdgeSession},
    facts::Values,
    keys::{KeyAxiom, Members},
    violations::Set,
};
use crate::engine::id::Id;
use sort_governor::ColumnSession;
use std::io;

/// Finds the members with the same key by comparing any two of them.
///
/// Two members stay a couple for as long as they share a value of each property, however many
/// values they share. So `n` members never take more than `n * (n - 1) / 2` couples, and each
/// property takes one row for each couple and each value of its first member.
pub(super) struct Couples<'a> {
    facts: &'a Candidates,
    /// Rows that were sorted so far.
    #[cfg(test)]
    pub work: u64,
}
/// Counts the rows and the members of one key.
pub(super) struct Count {
    /// Its place in the batch.
    pub key: u64,
    pub rows: u64,
    members: u64,
    last: u64,
}
impl Count {
    /// Whether there are more than `least` rows, and the members make fewer couples than that.
    pub fn has_fewer_couples(&self, least: u64) -> bool {
        let members = u128::from(self.members);
        self.rows > least && u128::from(self.rows) > members * (members - 1) / 2
    }
}
impl<'a> Couples<'a> {
    pub const fn new(facts: &'a Candidates) -> Self {
        Self {
            facts,
            #[cfg(test)]
            work: 0,
        }
    }
    /// The rows and the members of each key.
    pub async fn counts(groups: &Members) -> io::Result<Vec<Count>> {
        // bounded: one for each key of a batch.
        let mut counts: Vec<Count> = Vec::new();
        let mut rows = groups.cursor();
        while let Some(rows) = rows.next().await? {
            for [key, member, _] in rows {
                match counts.last_mut() {
                    Some(count) if count.key == *key => {
                        count.rows += 1;
                        count.members += u64::from(count.last != *member);
                        count.last = *member;
                    }
                    _ => counts.push(Count {
                        key: *key,
                        rows: 1,
                        members: 1,
                        last: *member,
                    }),
                }
            }
        }
        Ok(counts)
    }
    /// Make members of the groups of the key at a place equal if they have the same key. The
    /// answer is whether there are any.
    pub async fn find(
        &mut self,
        groups: &Members,
        (place, key): (u64, &KeyAxiom),
        edges: &mut EdgeSession,
    ) -> io::Result<bool> {
        let members = self.members(groups, place).await?;
        let mut couples = self.all(&members).await?;
        for property in &key.properties {
            if couples.is_empty() {
                return Ok(false);
            }
            couples = self.sharing(&couples, &members, *property).await?;
        }
        self.state(&couples, key, edges).await?;
        Ok(!couples.is_empty())
    }
    async fn members(&self, groups: &Members, place: u64) -> io::Result<Set> {
        let mut members = self.facts.env().sort();
        let mut rows = groups.range([place, 0, 0]..=[place, u64::MAX, u64::MAX]);
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut rows: Vec<_> = rows.iter().map(|[_, member, _]| [*member]).collect();
            rows.dedup();
            members.extend(&rows).await?;
        }
        Ok(members.finish().await?)
    }
    /// Any two of the members, the smaller one first.
    async fn all(&self, members: &Set) -> io::Result<Pairs> {
        let mut couples = self.facts.env().sort();
        let mut firsts = members.cursor();
        let mut others = members.cursor();
        while let Some(firsts) = firsts.next().await? {
            for [first] in firsts {
                others.restart([first + 1]..);
                while let Some(others) = others.next().await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = others.iter().map(|[other]| [*first, *other]).collect();
                    couples.extend(&rows).await?;
                }
            }
        }
        Ok(couples.finish().await?)
    }
    /// The couples that share a value of a property.
    async fn sharing(&mut self, couples: &Pairs, members: &Set, property: Id) -> io::Result<Pairs> {
        let env = self.facts.env();
        let values = self.values(members, property).await?;
        // The second one of a couple, a value of the first one, and that.
        let mut wanted: ColumnSession<[u64; 3], 3, Env> = env.sort();
        let mut own = values.cursor();
        let mut rows = couples.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let first = rows[0][0];
                own.restart([first, 0]..=[first, u64::MAX]);
                while let Some(own) = own.next().await? {
                    for [_, value] in own {
                        let rows = rows.iter().map(|[_, other]| [*other, *value, first]);
                        // bounded: one block of rows.
                        wanted.extend(&rows.collect::<Vec<_>>()).await?;
                    }
                }
            }
        }
        let wanted = wanted.finish().await?;
        #[cfg(test)]
        {
            self.work += values.rows() + wanted.rows();
        }
        let mut sharing = env.sort();
        let mut own = values.cursor();
        let mut rows = wanted.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[..2] == b[..2]) {
                let [other, value, _] = rows[0];
                let found = own.seek(&[other, value]).await?;
                if found.is_some_and(|rows| rows[0] == [other, value]) {
                    // bounded: one block of rows.
                    let rows: Vec<_> = rows.iter().map(|[_, _, first]| [*first, other]).collect();
                    sharing.extend(&rows).await?;
                }
            }
        }
        Ok(sharing.finish().await?)
    }
    /// The members with their values of a property.
    async fn values(&self, members: &Set, property: Id) -> io::Result<Pairs> {
        let mut all = self.facts.env().sort();
        let mut values = Values::open(self.facts, property, Order::Pso).await?;
        // bounded: one block of rows.
        let mut found = Vec::new();
        let mut rows = members.cursor();
        while let Some(rows) = rows.next().await? {
            for [member] in rows {
                values.turn_to(*member);
                while values.next(&mut found).await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = found.iter().map(|value| [*member, *value]).collect();
                    all.extend(&rows).await?;
                }
            }
        }
        Ok(all.finish().await?)
    }
    /// State that both members of each couple are equal. All are stated, also those that
    /// follow from others: in a class with a contradiction some of the others are left out.
    async fn state(
        &self,
        couples: &Pairs,
        key: &KeyAxiom,
        edges: &mut EdgeSession,
    ) -> io::Result<()> {
        let [class, has_key, list] = key.fact.map(Id::number);
        let mut rows = couples.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter();
            // bounded: one block of rows.
            let rows: Vec<_> = rows.map(|[a, b]| [*a, *b, has_key, list, class]).collect();
            edges.extend(&rows).await?;
        }
        Ok(())
    }
}
