//! How many names the properties, restrictions and keys of all graphs made equal.
use super::{
    super::{Env, Handle, graph::Graph},
    Classes, Pairs,
    candidates::Candidates,
    cause::{Cause, CauseKind},
    renames::Lookup,
};
use crate::{
    engine::{
        combined::{Combined, CombinedBy, CombinedNames},
        id::Id,
    },
    reasoning::{ListReader, TripleCursor, TripleSource},
};
use sort_governor::ColumnSession;
use std::{io, sync::Arc};

/// What all graphs so far made equal.
pub(in crate::engine::store) struct CombinedCounts {
    /// A property, a graph, and how many of its names the property made equal to another.
    properties: ColumnSession<[u64; 3], 3, Env>,
    /// Keys are lists, which only their own graph has.
    keys: Combined,
}
impl CombinedCounts {
    pub fn new(env: &Arc<Env>) -> Self {
        Self {
            properties: env.sort_few(),
            keys: Combined::default(),
        }
    }
}

impl Graph {
    /// Remember how many names were made equal in this graph, and why.
    pub(in crate::engine::store) async fn count_combined(
        &mut self,
        classes: &Classes,
        names: &Pairs,
    ) -> io::Result<()> {
        let Some(vocabulary) = classes.vocabulary else {
            return Ok(());
        };
        let facts = Candidates {
            handle: self.handle.clone(),
            vocabulary,
            values: self.handle.0.env.sort_few().finish().await?,
            all: self.relation.view().runs(),
            added: Vec::new(),
        };
        let names = self.named_now(classes, names).await?;
        let graph = self.name.name().map_or(0, Id::number);
        let mut keys = Most::default();
        let mut counts = Counts::new(&names);
        let mut combined = self.handle.0.combined.lock().await;
        while let Some([number, count]) = counts.next().await? {
            let mut cause = Cause::from_number(number);
            if cause.kind() == CauseKind::Key {
                keys.add([number, count]);
                continue;
            }
            if !facts.is_unique(cause.term()).await? {
                cause = Cause::new(CauseKind::OneValue, cause.term());
            }
            let row = [cause.number(), graph, count];
            combined.properties.extend(&[row]).await?;
        }
        let mut lists = ListReader::new(&facts, vocabulary.of_lists());
        for [number, names] in keys.first {
            let list = Cause::from_number(number).term();
            let mut texts = Vec::new();
            let mut others = 0;
            // The members of this key were compared, so it is a list.
            if let Ok(mut properties) = lists.members(&list).await? {
                let shown = CombinedBy::shown(properties.length());
                others = (properties.length() - shown) as u64;
                while texts.len() < shown
                    && let Some(property) = lists.next(&mut properties).await?
                {
                    texts.push(self.handle.text(property).await?);
                }
            }
            let by = CombinedBy::Key(texts, others);
            combined.keys.add(CombinedNames { by, names });
        }
        combined.keys.add_others(keys.others);
        Ok(())
    }
    /// The same rows, with the names that the properties and lists have at the end.
    async fn named_now(&self, classes: &Classes, names: &Pairs) -> io::Result<Pairs> {
        let env: &Arc<Env> = &self.handle.0.env;
        let Some(renames) = classes.renames() else {
            return Ok(names.clone());
        };
        // Each kind has its terms in ascending order.
        let mut properties = Lookup::new(renames);
        let mut lists = Lookup::new(renames);
        let mut renamed = env.sort();
        let mut rows = names.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let cause = Cause::from_number(rows[0][0]);
                let terms = match cause.kind() {
                    CauseKind::Key => &mut lists,
                    _ => &mut properties,
                };
                let term = terms.of(cause.term().number()).await?;
                let cause = Cause::new(cause.kind(), Id::from_number(term)).number();
                // bounded: one block of rows.
                let rows: Vec<_> = rows.iter().map(|[_, name]| [cause, *name]).collect();
                renamed.extend(&rows).await?;
            }
        }
        Ok(renamed.finish().await?)
    }
}
impl Candidates {
    /// Whether a property is functional or inverse functional. If it is not, only a
    /// restriction can make its values equal.
    async fn is_unique(&self, property: Id) -> io::Result<bool> {
        let vocabulary = &self.vocabulary;
        for class in [vocabulary.functional, vocabulary.inverse_functional] {
            let pattern = [Some(property), Some(vocabulary.rdf_type), Some(class)];
            if self.scan(pattern).await?.next().await?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Handle {
    /// What made the most names equal, over all graphs.
    pub async fn combined(&self) -> io::Result<Combined> {
        let shared = &self.0;
        let mut counts = shared.combined.lock().await;
        let counts = std::mem::replace(&mut *counts, CombinedCounts::new(&shared.env));
        let properties = counts.properties.finish().await?;
        let mut most = Most::default();
        let mut last: Option<[u64; 2]> = None;
        let mut rows = properties.cursor();
        while let Some(rows) = rows.next().await? {
            for [property, _, count] in rows {
                match &mut last {
                    Some([known, all]) if known == property => *all += count,
                    _ => {
                        if let Some(done) = last.replace([*property, *count]) {
                            most.add(done);
                        }
                    }
                }
            }
        }
        if let Some(done) = last {
            most.add(done);
        }
        let mut combined = counts.keys;
        for [number, names] in most.first {
            let cause = Cause::from_number(number);
            let property = self.text(cause.term()).await?;
            let by = match cause.kind() {
                CauseKind::OneValue => CombinedBy::OneValue(property),
                _ => CombinedBy::Property(property),
            };
            combined.add(CombinedNames { by, names });
        }
        combined.add_others(most.others);
        Ok(combined)
    }
}
/// Counts the rows of each cause.
struct Counts {
    rows: sort_governor::ColumnCursor<[u64; 2], 2, Env>,
}
impl Counts {
    fn new(names: &Pairs) -> Self {
        Self {
            rows: names.cursor(),
        }
    }
    async fn next(&mut self) -> io::Result<Option<[u64; 2]>> {
        let mut counted: Option<[u64; 2]> = None;
        while let Some(rows) = self.rows.fill().await? {
            let [cause, count] = *counted.get_or_insert([rows[0][0], 0]);
            let same = rows.partition_point(|row| row[0] <= cause);
            if same == 0 {
                break;
            }
            self.rows.consume(same);
            counted = Some([cause, count + same as u64]);
        }
        Ok(counted)
    }
}
/// The causes with the most names, without those for which there is no room.
#[derive(Default)]
struct Most {
    // bounded: `Combined::LISTED` and one.
    first: Vec<[u64; 2]>,
    others: u64,
}
impl Most {
    fn add(&mut self, cause: [u64; 2]) {
        // Causes come in ascending order, so of two with as many names the first stays.
        let place = self.first.partition_point(|[_, names]| *names >= cause[1]);
        self.first.insert(place, cause);
        if self.first.len() > Combined::LISTED {
            self.first.pop();
            self.others += 1;
        }
    }
}
