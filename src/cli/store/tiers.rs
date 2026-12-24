//! Distinct rows that arrive in parts, as few sorted runs.
use super::Env;
use sort_governor::{ColumnRow, ColumnRun};
use std::{io, sync::Arc};

pub(super) struct Tiers<R: ColumnRow<N>, const N: usize> {
    /// Each run is at least twice as long as the next one, so they stay few.
    runs: Vec<ColumnRun<R, N, Env>>,
}
impl<R: ColumnRow<N>, const N: usize> Default for Tiers<R, N> {
    fn default() -> Self {
        Self { runs: Vec::new() }
    }
}
impl<R: ColumnRow<N>, const N: usize> Tiers<R, N> {
    pub fn runs(&self) -> &[ColumnRun<R, N, Env>] {
        &self.runs
    }
    /// Add a run. A row that is in two runs is one row again when they are merged.
    pub async fn push(&mut self, env: &Arc<Env>, run: ColumnRun<R, N, Env>) -> io::Result<()> {
        if run.is_empty() {
            return Ok(());
        }
        self.runs.push(run);
        let mut from = self.runs.len() - 1;
        let mut rows = self.runs[from].rows();
        while from > 0 && self.runs[from - 1].rows() < 2 * rows {
            from -= 1;
            rows += self.runs[from].rows();
        }
        self.merge(env, from).await
    }
    async fn merge(&mut self, env: &Arc<Env>, from: usize) -> io::Result<()> {
        if self.runs.len() - from < 2 {
            return Ok(());
        }
        let mut session = env.sort();
        for run in &self.runs[from..] {
            session.push_run(run.clone());
        }
        let merged = session.finish().await?;
        self.runs.truncate(from);
        self.runs.push(merged);
        Ok(())
    }
    /// All rows as one run. `None` if there is no row.
    pub async fn single(&mut self, env: &Arc<Env>) -> io::Result<Option<&ColumnRun<R, N, Env>>> {
        self.merge(env, 0).await?;
        Ok(self.runs.first())
    }
}
