//! Which names are equal because of a property, and not because the facts say so.
use super::{
    super::Env,
    EdgeRow, Edges, Pairs, Ranks,
    cause::{Cause, CauseKind},
    components::Components,
    renames::Lookup,
};
use crate::engine::id::{Id, TermClass};
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, sync::Arc};

/// Two terms and the [`Cause`] that makes them equal, or `owl:sameAs`.
type Link = [u64; 3];
type Links = ColumnRun<Link, 3, Env>;

/// Links, divided by whether some names make their two terms equal.
struct Split {
    equal: Links,
    /// Each with the names of its terms in their place.
    others: Links,
}
/// Finds the terms that properties, restrictions and keys make equal.
pub(super) struct Causes<'a> {
    pub env: &'a Arc<Env>,
    pub ranks: &'a Ranks,
    pub limit: usize,
    pub same_as: u64,
    pub has_key: u64,
}
impl Causes<'_> {
    /// Each cause of one step with every name that it makes equal to another.
    ///
    /// `renames` are those of the step, without equalities that cannot be. Two terms
    /// that are equal by the facts `owl:sameAs` alone are not equal because of a
    /// property, and count as one name. So the number of names does not depend on which
    /// pairs the edges have.
    pub async fn of(&self, edges: &Edges, renames: &Pairs) -> io::Result<Pairs> {
        let true_links = self.split(&self.links(edges).await?, renames).await?.equal;
        let stated = self.stated(&true_links).await?;
        let components = Components {
            env: self.env,
            ranks: self.ranks,
            limit: self.limit,
        };
        let stated = components.of_links(stated).await?;
        let caused = self.split(&true_links, &stated).await?.others;
        let mut names = self.env.sort();
        let mut rows = caused.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: two for each row of one block.
            let rows: Vec<_> = rows
                .iter()
                .flat_map(|[a, b, p]| [[*p, *a], [*p, *b]])
                .collect();
            names.extend(&rows).await?;
        }
        Ok(names.finish().await?)
    }
    fn cause(&self, [_, _, p, o, _]: &EdgeRow) -> u64 {
        if *p == self.has_key {
            Cause::new(CauseKind::Key, Id::from_number(*o)).number()
        } else {
            *p
        }
    }
    /// The edges without those between two literals, which are no names, unless a fact
    /// states them.
    async fn links(&self, edges: &Edges) -> io::Result<Links> {
        let is_literal = |term| matches!(Id::from_number(term).class(), TermClass::Literal(_));
        let mut links = self.env.sort();
        let mut rows = edges.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|edge| [edge[0], edge[1], self.cause(edge)]);
            let rows =
                rows.filter(|[a, b, p]| *p == self.same_as || !(is_literal(*a) && is_literal(*b)));
            // bounded: one block of rows.
            let rows: Vec<Link> = rows.collect();
            links.extend(&rows).await?;
        }
        Ok(links.finish().await?)
    }
    /// The terms that facts `owl:sameAs` make equal.
    async fn stated(&self, links: &Links) -> io::Result<Pairs> {
        let mut stated = self.env.sort();
        let mut rows = links.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().filter(|[.., p]| *p == self.same_as);
            // bounded: one block of rows.
            let rows: Vec<_> = rows.map(|[a, b, _]| [*a, *b]).collect();
            stated.extend(&rows).await?;
        }
        Ok(stated.finish().await?)
    }
    async fn split(&self, links: &Links, renames: &Pairs) -> io::Result<Split> {
        let mut by_second: ColumnSession<[u64; 4], 4, Env> = self.env.sort();
        let mut names = Lookup::new(renames);
        let mut rows = links.cursor();
        while let Some(rows) = rows.next().await? {
            for [a, b, p] in rows {
                by_second
                    .extend(&[[*b, *a, *p, names.of(*a).await?]])
                    .await?;
            }
        }
        let by_second = by_second.finish().await?;
        let [mut equal, mut others] = [self.env.sort(), self.env.sort()];
        let mut names = Lookup::new(renames);
        let mut rows = by_second.cursor();
        while let Some(rows) = rows.next().await? {
            for [b, a, p, name] in rows {
                let other = names.of(*b).await?;
                if other == *name {
                    equal.extend(&[[*a, *b, *p]]).await?;
                } else {
                    others.extend(&[[*name, other, *p]]).await?;
                }
            }
        }
        Ok(Split {
            equal: equal.finish().await?,
            others: others.finish().await?,
        })
    }
}
