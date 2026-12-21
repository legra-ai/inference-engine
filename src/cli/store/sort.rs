//! External sorting, merging and subtraction of runs.
use super::{
    Env,
    block::BLOCK_ROWS,
    key::{Key, KeyRange},
    run::{Block, Run, RunBuilder, RunCursor},
};
use std::{cmp::Reverse, collections::BinaryHeap, io, sync::Arc};

/// Rows of the smallest part of a merge that is worth a task of its own.
const PART_ROWS: u64 = 256 * 1024;

/// Collects keys in any order and returns them sorted and distinct.
pub(super) struct Sorter {
    env: Arc<Env>,
    buffer: Vec<Key>,
    limit: usize,
    runs: Vec<Arc<Run>>,
}
impl Sorter {
    pub fn new(env: &Arc<Env>) -> Self {
        Self {
            env: env.clone(),
            buffer: Vec::new(),
            limit: env.budget.sorted_rows(),
            runs: Vec::new(),
        }
    }
    /// Sort rows that are in memory already, on every worker.
    pub async fn sort_all(
        env: &Arc<Env>,
        mut rows: Vec<Key>,
        excluded: &[Arc<Run>],
    ) -> io::Result<Run> {
        let part = rows
            .len()
            .div_ceil(env.budget.workers())
            .max(PART_ROWS as usize / 4);
        if rows.len() <= part {
            let mut sorter = Self::new(env);
            sorter.buffer = rows;
            return sorter.finish(excluded).await;
        }
        let mut tasks = Vec::new();
        while !rows.is_empty() {
            let mut sorter = Self::new(env);
            sorter.buffer = rows.split_off(rows.len().saturating_sub(part));
            rows.shrink_to_fit();
            tasks.push(tokio::spawn(sorter.into_runs()));
        }
        let mut runs = Vec::new();
        for task in tasks {
            runs.extend(task.await.map_err(io::Error::other)??);
        }
        merge(env, runs, excluded).await
    }
    pub async fn extend(&mut self, keys: impl Iterator<Item = Key>) -> io::Result<()> {
        self.buffer.extend(keys);
        if self.buffer.len() >= self.limit {
            self.spill().await?;
        }
        Ok(())
    }
    fn sort(&mut self) {
        self.buffer.sort_unstable();
        self.buffer.dedup();
    }
    async fn spill(&mut self) -> io::Result<()> {
        self.sort();
        // Mostly duplicates: go on filling the same buffer.
        if self.buffer.len() < self.limit / 2 {
            return Ok(());
        }
        let mut builder = RunBuilder::new(&self.env);
        builder.extend(&self.buffer).await?;
        self.buffer.clear();
        self.runs.push(Arc::new(Run::new(builder.finish().await?)));
        Ok(())
    }
    /// The runs so far, with the rest of the buffer as the last one.
    pub async fn into_runs(mut self) -> io::Result<Vec<Arc<Run>>> {
        self.sort();
        if !self.buffer.is_empty() {
            let mut builder = RunBuilder::new(&self.env);
            builder.extend(&self.buffer).await?;
            self.runs.push(Arc::new(Run::new(builder.finish().await?)));
        }
        Ok(self.runs)
    }
    /// All distinct keys that `excluded` does not have.
    pub async fn finish(mut self, excluded: &[Arc<Run>]) -> io::Result<Run> {
        if self.runs.is_empty() {
            self.sort();
            Subtraction::new(excluded, KeyRange::ALL)
                .retain_new(&mut self.buffer)
                .await?;
            let mut builder = RunBuilder::new(&self.env);
            builder.extend(&self.buffer).await?;
            return Ok(Run::new(builder.finish().await?));
        }
        let env = self.env.clone();
        merge(&env, self.into_runs().await?, excluded).await
    }
}

/// Reads runs forward to remove their keys from sorted ones.
pub(super) struct Subtraction {
    cursors: Vec<RunCursor>,
}
impl Subtraction {
    pub fn new(runs: &[Arc<Run>], range: KeyRange) -> Self {
        Self {
            cursors: runs
                .iter()
                .map(|run| RunCursor::new(run.clone(), range))
                .collect(),
        }
    }
    /// Remove every key that a run has. Keys are sorted, also over several calls.
    pub async fn retain_new(&mut self, keys: &mut Vec<Key>) -> io::Result<()> {
        for cursor in &mut self.cursors {
            let (mut kept, mut at) = (0, 0);
            while at < keys.len() {
                if !cursor.seek(keys[at]).await? {
                    keys.copy_within(at.., kept);
                    kept += keys.len() - at;
                    break;
                }
                let known = cursor.rest();
                let last = known[known.len() - 1];
                let mut position = 0;
                while at < keys.len() && keys[at] <= last {
                    let key = keys[at];
                    // Neighbours are the usual case; skip further in larger steps.
                    let mut step = 1;
                    while known[position] < key {
                        let far = position + step;
                        if far < known.len() && known[far] <= key {
                            position = far;
                            step *= 2;
                        } else if step > 1 {
                            step = 1;
                        } else {
                            position += 1;
                        }
                    }
                    if known[position] != key {
                        keys[kept] = key;
                        kept += 1;
                    }
                    at += 1;
                }
                cursor.consume(position);
            }
            keys.truncate(kept);
        }
        Ok(())
    }
}

/// Merge sorted runs into one without the keys that `excluded` has.
pub(super) async fn merge(
    env: &Arc<Env>,
    mut runs: Vec<Arc<Run>>,
    excluded: &[Arc<Run>],
) -> io::Result<Run> {
    let workers = env.budget.workers();
    // Too many runs to read at once are first merged in groups.
    let most = env.budget.fan_in(1);
    while runs.len() > most {
        let group = runs.drain(..most).collect();
        runs.push(Arc::new(Box::pin(merge(env, group, &[])).await?));
    }
    let rows: u64 = runs.iter().map(|run| run.rows).sum();
    let cursors = (runs.len() + excluded.len()).max(1);
    let affordable = (env.budget.fan_in(1) * 2 / cursors).max(1);
    let parts = (rows / PART_ROWS + 1).min(workers.min(affordable) as u64) as usize;
    if parts == 1 {
        let blocks = merge_part(env.clone(), runs, excluded.to_vec(), KeyRange::ALL).await?;
        return Ok(Run::new(blocks));
    }
    let mut tasks = Vec::new();
    for range in split(&runs, parts) {
        let part = merge_part(env.clone(), runs.clone(), excluded.to_vec(), range);
        tasks.push(tokio::spawn(part));
    }
    let mut blocks: Vec<Block> = Vec::new();
    for task in tasks {
        blocks.extend(task.await.map_err(io::Error::other)??);
    }
    Ok(Run::new(blocks))
}
/// Consecutive key ranges with about equal numbers of blocks.
fn split(runs: &[Arc<Run>], parts: usize) -> Vec<KeyRange> {
    // bounded: a sample of at most 64 keys for each run and part.
    let mut sample = Vec::new();
    for run in runs {
        let step = (run.blocks().len() / (64 * parts)).max(1);
        sample.extend(run.blocks().iter().step_by(step).map(|block| block.first));
    }
    sample.sort_unstable();
    let mut ranges = Vec::with_capacity(parts);
    let mut first = KeyRange::ALL.first;
    for part in 1..parts {
        let next = sample[sample.len() * part / parts];
        if next > first {
            let last = Key::from_number(next.number() - 1);
            ranges.push(KeyRange { first, last });
            first = next;
        }
    }
    ranges.push(KeyRange {
        first,
        last: Key::MAX,
    });
    ranges
}
async fn merge_part(
    env: Arc<Env>,
    runs: Vec<Arc<Run>>,
    excluded: Vec<Arc<Run>>,
    range: KeyRange,
) -> io::Result<Vec<Block>> {
    let mut subtraction = Subtraction::new(&excluded, range);
    let mut builder = RunBuilder::new(&env);
    let mut cursors = Vec::with_capacity(runs.len());
    let mut heads = BinaryHeap::with_capacity(runs.len());
    for run in runs {
        let mut cursor = RunCursor::new(run, range);
        if cursor.fill().await? {
            heads.push(Reverse((cursor.rest()[0], cursors.len())));
            cursors.push(cursor);
        }
    }
    let mut output: Vec<Key> = Vec::with_capacity(2 * BLOCK_ROWS);
    let mut last = None;
    while let Some(Reverse((_, index))) = heads.pop() {
        let cursor = &mut cursors[index];
        // Take everything from this run that comes before the next run's key.
        let limit = heads.peek().map_or(Key::MAX, |Reverse((key, _))| *key);
        let rest = cursor.rest();
        let count = match rest.iter().take(8).position(|key| *key > limit) {
            Some(near) => near,
            None => rest.partition_point(|key| *key <= limit),
        };
        let mut taken = &rest[..count];
        if taken.first() == last.as_ref() {
            taken = &taken[1..];
        }
        output.extend_from_slice(taken);
        last = output.last().copied().or(last);
        cursor.consume(count);
        if cursor.fill().await? {
            heads.push(Reverse((cursor.rest()[0], index)));
        }
        if output.len() >= BLOCK_ROWS {
            subtraction.retain_new(&mut output).await?;
            builder.extend(&output).await?;
            output.clear();
        }
    }
    subtraction.retain_new(&mut output).await?;
    builder.extend(&output).await?;
    builder.finish().await
}
