//! The terms that the table has no room for, as sorted hashes.
use super::{
    super::{Env, batch::Batch, tiers::Tiers},
    Dictionary, TextHash,
};
use sort_governor::ColumnRun;
use std::{io, sync::Arc};

/// 40 bits of each hash of a text, and the ordinal of the term.
pub(super) type HashRow = [u64; 3];
pub(super) type Hashes = Tiers<HashRow, 3>;
type HashRun = ColumnRun<HashRow, 3, Env>;

impl TextHash {
    pub(super) const fn row(self, check: u64, ordinal: u64) -> HashRow {
        const MASK: u64 = (1 << 40) - 1;
        [self.0 & MASK, check & MASK, ordinal]
    }
}

/// A term to find: its row without the ordinal, its batch, and its place there.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Wanted {
    row: HashRow,
    batch: u32,
    index: u32,
}
/// The ordinals of the terms of some batches; 0 for an unknown one.
pub(super) type Known = Vec<Vec<u64>>;

impl Dictionary {
    /// Find terms in the frozen runs by one forward pass over each.
    pub(super) async fn find_frozen(
        &self,
        batches: &[Arc<Batch>],
        runs: &[HashRun],
    ) -> io::Result<Known> {
        let mut known: Known = batches.iter().map(|b| vec![0; b.len()]).collect();
        let workers = self.env.budget.workers();
        for run in runs {
            // Most terms are in the first run, which is the largest.
            let wanted = self.wanted(batches, &known);
            let part = wanted.len().div_ceil(workers).max(1024);
            let mut tasks = tokio::task::JoinSet::new();
            for wanted in wanted.chunks(part) {
                tasks.spawn(Self::find_in(run.clone(), wanted.to_vec()));
            }
            while let Some(found) = tasks.join_next().await {
                for (wanted, ordinal) in found.map_err(io::Error::other)?? {
                    known[wanted.batch as usize][wanted.index as usize] = ordinal;
                }
            }
        }
        Ok(known)
    }
    /// The terms that are not known, sorted by their hashes.
    fn wanted(&self, batches: &[Arc<Batch>], known: &Known) -> Vec<Wanted> {
        // bounded: one entry per term of a bounded group of batches.
        let mut wanted = Vec::new();
        for (number, (batch, known)) in batches.iter().zip(known).enumerate() {
            let unknown = known
                .iter()
                .enumerate()
                .filter(|(_, ordinal)| **ordinal == 0);
            wanted.extend(unknown.map(|(index, _)| {
                let term = batch.term(index);
                Wanted {
                    row: term.hash.row(self.check(term.text), 0),
                    batch: number as u32,
                    index: index as u32,
                }
            }));
        }
        wanted.sort_unstable();
        wanted
    }
    async fn find_in(run: HashRun, wanted: Vec<Wanted>) -> io::Result<Vec<(Wanted, u64)>> {
        let mut found = Vec::new();
        let mut cursor = run.cursor();
        for wanted in wanted {
            let Some(rows) = cursor.seek(&wanted.row).await? else {
                break;
            };
            let [hash, check, ordinal] = rows[0];
            if wanted.row[..2] == [hash, check] {
                found.push((wanted, ordinal));
            }
        }
        Ok(found)
    }
}
