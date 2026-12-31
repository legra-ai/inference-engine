//! Literals that rules write on the drafts of a graph.
//!
//! Such a conclusion can be a temporary fact, and is gone in the end. So a draft keeps each one
//! with the literals that its rule names. The graph gets the literals of those that stay.
use super::{
    super::{Env, graph::Graph, key::Key, run::Keys, stated::Stated},
    Asked, Classes,
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};
use tokio::sync::Mutex;

/// A conclusion as predicate, object and subject, and a literal that its rule names.
pub(in crate::engine::store) type DraftedRow = [u64; 4];
/// What the rules of one draft wrote.
pub(in crate::engine::store) type DraftedRun = ColumnRun<DraftedRow, 4, Env>;

/// Gets what the rules write that run on one draft.
pub(in crate::engine::store) struct Drafted {
    rows: Mutex<ColumnSession<DraftedRow, 4, Env>>,
}
impl Drafted {
    pub fn new(env: &Arc<Env>) -> Arc<Self> {
        Arc::new(Self {
            rows: Mutex::new(env.sort_few()),
        })
    }
    /// Take these rows.
    pub async fn keep(&self, rows: &mut Vec<DraftedRow>) -> io::Result<()> {
        self.rows.lock().await.extend(rows).await?;
        rows.clear();
        Ok(())
    }
    pub async fn finish(&self, env: &Arc<Env>) -> io::Result<DraftedRun> {
        let rows = std::mem::replace(&mut *self.rows.lock().await, env.sort_few());
        Ok(rows.finish().await?)
    }
}
impl Graph {
    /// This is the last draft, and these facts are left of what rules concluded on all of them.
    /// So it is certain now which literals the graph gets.
    pub(in crate::engine::store) async fn settle_literals(
        &mut self,
        written: &[DraftedRun],
        facts: &Keys,
        stated: &Stated,
    ) -> io::Result<()> {
        let Some(asked) = self.classes().map(Classes::asked).cloned() else {
            return Ok(());
        };
        let mut gone = asked.settle(written, facts, stated).await?;
        stated.keep_absent(&mut gone).await?;
        let rows = std::iter::once(facts).chain(stated.runs.iter());
        self.keep_unopened(rows, &mut gone).await?;
        asked.lose(&gone);
        Ok(())
    }
}
impl Asked {
    /// Take the literals of the conclusions that stay. Returns those that a draft had, but maybe
    /// only from a conclusion that is gone.
    async fn settle(
        &self,
        written: &[DraftedRun],
        facts: &Keys,
        stated: &Stated,
    ) -> io::Result<BTreeSet<u64>> {
        // Whether a conclusion with the literal stays.
        // bounded: the constants of one finite program.
        let mut stay: BTreeMap<u64, bool> = BTreeMap::new();
        for written in written {
            for keys in std::iter::once(facts).chain(stated.runs.iter()) {
                let (mut rows, mut known) = (written.cursor(), keys.cursor());
                while let Some(rows) = rows.next().await? {
                    for [p, o, s, literal] in rows {
                        let key = Key::pack([*p, *o, *s]);
                        // Both are in the same order.
                        let next = known.seek(&key).await?;
                        let stays = next.is_some_and(|next| next[0] == key);
                        *stay.entry(*literal).or_default() |= stays;
                    }
                }
            }
        }
        let doubtful = self.end_drafts();
        // bounded: as `stay`.
        let mut gone = BTreeSet::new();
        for (literal, stays) in stay {
            if stays {
                self.write(literal);
            } else if doubtful.contains(&literal) {
                gone.insert(literal);
            }
        }
        Ok(gone)
    }
}
impl Stated {
    /// Leave the literals that no statement has as its object. This reads the input, but only if
    /// a draft had one of them before another literal with its value.
    async fn keep_absent(&self, literals: &mut BTreeSet<u64>) -> io::Result<()> {
        for keys in self.runs.iter() {
            let mut rows = keys.cursor();
            while !literals.is_empty()
                && let Some(rows) = rows.next().await?
            {
                for key in rows {
                    literals.remove(&key.fields()[1]);
                }
            }
        }
        Ok(())
    }
}
