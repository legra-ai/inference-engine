//! How many names the properties of all graphs made equal.
use super::{
    super::{Env, Handle, graph::Graph},
    Classes, Pairs,
    renames::Lookup,
};
use crate::cli::{
    combined::{Combined, CombinedNames},
    id::Id,
};
use sort_governor::ColumnSession;
use std::{io, sync::Arc};

/// A property, a graph, and how many of its names the property made equal to another.
pub(in crate::cli::store) type CombinedSession = ColumnSession<[u64; 3], 3, Env>;

impl Graph {
    /// Remember how many names each property made equal in this graph.
    pub(in crate::cli::store) async fn count_combined(
        &self,
        classes: &Classes,
        names: &Pairs,
    ) -> io::Result<()> {
        let names = self.named_now(classes, names).await?;
        let mut combined = self.handle.0.combined.lock().await;
        let graph = self.name.name().map_or(0, Id::number);
        let mut last: Option<(u64, u64)> = None;
        let mut rows = names.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let (property, count) = (rows[0][0], rows.len() as u64);
                match &mut last {
                    // Its rows go on in the next block.
                    Some((known, all)) if *known == property => *all += count,
                    _ => {
                        if let Some((property, count)) = last.replace((property, count)) {
                            combined.extend(&[[property, graph, count]]).await?;
                        }
                    }
                }
            }
        }
        if let Some((property, count)) = last {
            combined.extend(&[[property, graph, count]]).await?;
        }
        Ok(())
    }
    /// The same rows, with the names that the properties have at the end.
    async fn named_now(&self, classes: &Classes, names: &Pairs) -> io::Result<Pairs> {
        let env: &Arc<Env> = &self.handle.0.env;
        let Some(renames) = classes.renames() else {
            return Ok(names.clone());
        };
        let mut properties = Lookup::new(renames);
        let mut renamed = env.sort();
        let mut rows = names.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let property = properties.of(rows[0][0]).await?;
                // bounded: one block of rows.
                let rows: Vec<_> = rows.iter().map(|[_, name]| [property, *name]).collect();
                renamed.extend(&rows).await?;
            }
        }
        Ok(renamed.finish().await?)
    }
}

impl Handle {
    /// The properties that made the most names equal, over all graphs.
    pub async fn combined(&self) -> io::Result<Combined> {
        let shared = &self.0;
        let mut session = shared.combined.lock().await;
        let session = std::mem::replace(&mut *session, shared.env.sort_few());
        let counts = session.finish().await?;
        let mut most = Most::default();
        let mut last: Option<[u64; 2]> = None;
        let mut rows = counts.cursor();
        while let Some(rows) = rows.next().await? {
            for [property, _, count] in rows {
                match &mut last {
                    Some([known, all]) if known == property => *all += count,
                    _ => most.add(last.replace([*property, *count])),
                }
            }
        }
        most.add(last);
        let mut properties = Vec::with_capacity(most.first.len());
        for [property, names] in most.first {
            let property = self.text(Id::from_number(property)).await?;
            properties.push(CombinedNames { property, names });
        }
        Ok(Combined {
            properties,
            others: most.others,
        })
    }
}
/// The properties with the most names, without those for which there is no room.
#[derive(Default)]
struct Most {
    // bounded: `Combined::LISTED` and one.
    first: Vec<[u64; 2]>,
    others: u64,
}
impl Most {
    fn add(&mut self, property: Option<[u64; 2]>) {
        let Some(property) = property else {
            return;
        };
        // Properties come in ascending order, so of two with as many names the first stays.
        let place = self
            .first
            .partition_point(|[_, names]| *names >= property[1]);
        self.first.insert(place, property);
        if self.first.len() > Combined::LISTED {
            self.first.pop();
            self.others += 1;
        }
    }
}
