//! Members of an `owl:AllDifferent`, which stay apart.
use super::{Pairs, candidates::Candidates, renames::Lookup, violations::ClassRow};
use crate::{
    engine::store::Env,
    reasoning::{OwlPairRule, PairLists},
};
use sort_governor::{ColumnRun, ColumnSession};
use std::io;

/// Finds the members of one list that some renames make equal.
///
/// It takes a row for each member, and not one for each pair of members.
pub(super) struct Exclusive<'a> {
    pub facts: &'a Candidates,
    pub renames: &'a Pairs,
}
impl Exclusive<'_> {
    /// The representative, the first cell of the list and the member, for each member that
    /// is equal to another one of the same list.
    pub async fn members(&self) -> io::Result<ColumnRun<ClassRow, 3, Env>> {
        let env = self.facts.env();
        let mut found: ColumnSession<ClassRow, 3, Env> = env.sort_few();
        let by_member = self.listed().await?;
        if by_member.is_empty() {
            return Ok(found.finish().await?);
        }
        let mut names = Lookup::new(self.renames);
        let mut by_list: ColumnSession<[u64; 3], 3, Env> = env.sort();
        let mut rows = by_member.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut named = Vec::with_capacity(rows.len());
            for [member, list] in rows {
                named.push([*list, names.of(*member).await?, *member]);
            }
            by_list.extend(&named).await?;
        }
        let by_list = by_list.finish().await?;
        let mut last: Option<[u64; 3]> = None;
        let mut rows = by_list.cursor();
        while let Some(rows) = rows.next().await? {
            for row in rows {
                if let Some(known) = last.replace(*row)
                    && known[..2] == row[..2]
                {
                    let both = [known, *row].map(|[list, class, member]| [class, list, member]);
                    found.extend(&both).await?;
                }
            }
        }
        Ok(found.finish().await?)
    }
    /// Each member with the first cell of its list. A malformed list has none; the run
    /// reports it at its end.
    async fn listed(&self) -> io::Result<Pairs> {
        let mut listed = self.facts.env().sort();
        if let Some(names) = &self.facts.vocabulary.pairs {
            let mut lists = PairLists::new(self.facts, names, &OwlPairRule::DIFFERENT);
            while let Some(list) = lists.next().await? {
                let Ok(mut members) = list.members else {
                    continue;
                };
                let head = list.axioms[1][2].number();
                while let Some(member) = lists.member(&mut members).await? {
                    listed.extend(&[[member.number(), head]]).await?;
                }
            }
        }
        Ok(listed.finish().await?)
    }
}
