//! The classes that pairs of equal terms form.
use super::{super::Env, Edges, Pairs, Ranks, forest::Forest};
use std::{io, sync::Arc};

/// Works out classes of any number of terms with a table of a limited size.
///
/// Each pass joins the pairs that fit in the table, and replaces the terms of the
/// others by the representatives so far. A term gets into the table only together
/// with one that it is equal to, so at least half of the table is done with after a
/// pass: `n` terms take about `2n / limit` passes over fewer and fewer pairs. The
/// representative of a class is its first term by [`Ranks::first`], whatever the
/// limit is.
pub(super) struct Components<'a> {
    pub env: &'a Arc<Env>,
    pub ranks: &'a Ranks,
    pub limit: usize,
}
impl Components<'_> {
    /// Every term of the edges that is not the representative of its class, with that.
    pub async fn of(&self, edges: &Edges) -> io::Result<Pairs> {
        self.of_links(self.links(edges).await?).await
    }
    /// The same for pairs of terms.
    pub async fn of_links(&self, mut links: Pairs) -> io::Result<Pairs> {
        let mut renames: Option<Pairs> = None;
        while !links.is_empty() {
            let mut forest = Forest::new(self.ranks, self.limit.max(2));
            let mut complete = true;
            let mut rows = links.cursor();
            while let Some(rows) = rows.next().await? {
                for [a, b] in rows {
                    complete &= forest.join(*a, *b);
                }
            }
            renames = Some(self.compose(renames, &mut forest).await?);
            if complete {
                break;
            }
            links = self.rest(&links, &mut forest).await?;
        }
        match renames {
            Some(renames) => Ok(renames),
            None => Ok(links),
        }
    }
    async fn links(&self, edges: &Edges) -> io::Result<Pairs> {
        let mut links = self.env.sort();
        let mut rows = edges.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let rows: Vec<_> = rows.iter().map(|[a, b, ..]| [*a, *b]).collect();
            links.extend(&rows).await?;
        }
        Ok(links.finish().await?)
    }
    /// The pairs that are not in one tree yet.
    async fn rest(&self, links: &Pairs, forest: &mut Forest<'_>) -> io::Result<Pairs> {
        let mut rest = self.env.sort();
        let mut rows = links.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|[a, b]| [forest.find(*a), forest.find(*b)]);
            // bounded: one block of rows.
            let rows: Vec<_> = rows.filter(|[a, b]| a != b).collect();
            rest.extend(&rows).await?;
        }
        Ok(rest.finish().await?)
    }
    /// The representatives of earlier passes can have got one themselves.
    async fn compose(&self, earlier: Option<Pairs>, forest: &mut Forest<'_>) -> io::Result<Pairs> {
        let mut renames = self.env.sort();
        if let Some(earlier) = earlier {
            let mut rows = earlier.cursor();
            while let Some(rows) = rows.next().await? {
                let rows = rows.iter().map(|[term, name]| [*term, forest.find(*name)]);
                // bounded: one block of rows.
                renames.extend(&rows.collect::<Vec<_>>()).await?;
            }
        }
        // bounded: `limit` terms.
        let new: Vec<_> = forest.renames().collect();
        renames.extend(&new).await?;
        Ok(renames.finish().await?)
    }
}
