//! Replaces terms by their representatives in the rows of a graph.
use super::{
    super::{
        Env,
        derive::Bounds,
        relation::Relation,
        run::{KeySession, Keys},
        tasks::Tasks,
    },
    Pairs,
    renames::{Renaming, Table},
};
use std::{io, sync::Arc};

/// Rows that go away, and those that come in their place.
struct Changes {
    removed: KeySession,
    moved: KeySession,
}
impl Changes {
    /// Rows that one task reads.
    const PART: u64 = 256 * 1024;

    async fn read(mut self, keys: Keys, part: Bounds, table: Arc<Table>) -> io::Result<Self> {
        let mut renaming = Renaming::new(&table);
        // bounded: one block of rows.
        let (mut removed, mut moved) = (Vec::new(), Vec::new());
        let mut rows = keys.range(part);
        while let Some(rows) = rows.next().await? {
            for key in rows {
                if let Some(new) = renaming.apply(*key) {
                    removed.push(*key);
                    moved.push(new);
                }
            }
            self.removed.extend(&removed).await?;
            self.moved.extend(&moved).await?;
            removed.clear();
            moved.clear();
        }
        self.removed.flush().await?;
        self.moved.flush().await?;
        Ok(self)
    }
}
impl Relation {
    /// Leave these rows out.
    pub(in super::super) async fn remove(
        &mut self,
        env: &Arc<Env>,
        removed: &Keys,
    ) -> io::Result<()> {
        let mut smaller = Vec::new();
        for (place, keys) in self.runs() {
            if let Some(kept) = Self::without(env, &keys, removed).await? {
                smaller.push((place, kept));
            }
        }
        self.replace(smaller);
        Ok(())
    }
    /// The other rows of a run. `None` if it has none of these.
    async fn without(env: &Arc<Env>, keys: &Keys, removed: &Keys) -> io::Result<Option<Keys>> {
        if removed.is_empty() {
            return Ok(None);
        }
        let mut kept = env.sort().without(removed.clone());
        kept.push_run(keys.clone());
        Ok(Some(kept.finish().await?))
    }
    /// Replace every term that has a representative. The rows that change leave their
    /// runs, and are returned with their new terms if they are new. The others stay as
    /// old as they are. The same happens to `others`. The table has `limit` terms at a time, so with `n` renames each
    /// row is read `n / limit` times.
    pub(in super::super) async fn rename(
        &mut self,
        env: &Arc<Env>,
        renames: &Pairs,
        others: Keys,
        limit: usize,
    ) -> io::Result<Keys> {
        let mut moved: KeySession = env.sort();
        moved.push_run(others);
        let mut names = renames.cursor();
        while let Some(table) = Table::next(&mut names, limit).await? {
            let table = Arc::new(table);
            // Rows that changed already can have more terms to replace.
            let earlier = moved.finish().await?;
            moved = env.sort();
            let runs: Vec<_> = self.runs().collect();
            let mut smaller = Vec::new();
            for (place, keys) in runs {
                let removed = Self::change(env, &keys, &table, &mut moved).await?;
                if let Some(kept) = Self::without(env, &keys, &removed).await? {
                    smaller.push((place, kept));
                }
            }
            self.replace(smaller);
            let removed = Self::change(env, &earlier, &table, &mut moved).await?;
            let kept = Self::without(env, &earlier, &removed).await?;
            moved.push_run(kept.unwrap_or(earlier));
        }
        let moved = moved.finish().await?;
        let mut new = self.others(env.sort());
        new.push_run(moved);
        Ok(new.finish().await?)
    }
    /// The rows of a run with a term to replace. They are added to `moved` with their
    /// new terms.
    async fn change(
        env: &Arc<Env>,
        keys: &Keys,
        table: &Arc<Table>,
        moved: &mut KeySession,
    ) -> io::Result<Keys> {
        let sort = || KeySession::with_storage(env.budget.plan(), env.clone()).distinct();
        let mut removed = sort();
        let read = |part| {
            let changes = Changes {
                removed: removed.fork(),
                moved: moved.fork().with_workers(1),
            };
            changes.read(keys.clone(), part, table.clone())
        };
        let parts = keys.split(.., Changes::PART).into_iter();
        // bounded: the parts of one run, which hold only what they flushed.
        let mut changes = Vec::new();
        let mut tasks = Tasks::new(env.budget.workers(), parts, read);
        while let Some(part) = tasks.next().await? {
            changes.push(part);
        }
        drop(tasks);
        for part in changes {
            removed.join(part.removed).await?;
            moved.join(part.moved).await?;
        }
        Ok(removed.with_workers(env.budget.workers()).finish().await?)
    }
}
