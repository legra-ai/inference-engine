//! Which runs of a relation become one.
use std::ops::Range;

/// The size of a run, as far as it decides that.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RunSize {
    pub rows: u64,
    /// How often the run was written again only to add far fewer rows.
    pub rewritten: u32,
}
impl RunSize {
    /// So many runs are merged together, or more.
    const MERGED: usize = 6;
    /// A run with so many times the rows of others is much larger.
    const MUCH: u64 = 4;
    /// Runs with fewer rows count as if they had so many.
    const SMALLEST: u64 = 4096;
    /// How often a run is written again for far fewer rows. A graph with few rounds then has few
    /// runs, and one with many rounds does not write its rows in each of them.
    const REWRITTEN: u32 = 2;

    /// Whether it has far more rows than others together.
    const fn is_much_larger(self, others: u64) -> bool {
        let others = if others > Self::SMALLEST {
            others
        } else {
            Self::SMALLEST
        };
        self.rows > Self::MUCH * others
    }
    /// Some runs that follow each other and that are worth merging.
    ///
    /// A run stays as it is if it is much larger than those after it together, and was already
    /// written again for so few. Otherwise a graph that grows a little in each round would be
    /// written again every few rounds.
    ///
    /// If there are none, one of the five runs before any run has more than four times its rows.
    /// So going back, the rows grow by a factor of four in every five runs or fewer, and there
    /// are at most `5 * (2 + log4(rows / 16384))` runs, in whatever order they came.
    pub fn worth_merging(runs: &[Self]) -> Option<Range<usize>> {
        // The newest runs first, so that everything is merged at once if it has about one size.
        (Self::MERGED..=runs.len()).rev().find_map(|end| {
            let mut after = 0;
            let merged = runs[..end].iter().rev().take_while(|run| {
                let stays = run.rewritten >= Self::REWRITTEN && run.is_much_larger(after);
                let is_last = after == 0;
                after += run.rows;
                is_last || !stays
            });
            let count = merged.count();
            (count >= Self::MERGED).then(|| end - count..end)
        })
    }
    /// The size of the run that these become.
    pub fn merged(runs: &[Self]) -> Self {
        let rows = runs.iter().map(|run| run.rows).sum();
        let largest = runs.iter().max_by_key(|run| run.rows);
        let rewritten = largest.filter(|run| run.is_much_larger(rows - run.rows));
        Self {
            rows,
            rewritten: rewritten.map_or(0, |run| run.rewritten + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RunSize;

    /// The runs of a relation, and how many rows were written again.
    #[derive(Default)]
    struct Runs {
        // bounded: the runs of one test.
        sizes: Vec<RunSize>,
        written: u64,
    }
    impl Runs {
        fn rows(&self) -> u64 {
            self.sizes.iter().map(|size| size.rows).sum()
        }
        fn merge(&mut self) {
            while let Some(part) = RunSize::worth_merging(&self.sizes) {
                let merged = RunSize::merged(&self.sizes[part.clone()]);
                self.written += merged.rows;
                self.sizes.splice(part, [merged]);
            }
            self.assert_few();
        }
        fn assert_few(&self) {
            let growth = (self.rows() as f64 / 16384.0).log(4.0).max(-1.0);
            let most = 5.0 * (2.0 + growth);
            assert!(self.sizes.len() as f64 <= most, "{:?}", self.sizes);
        }
        /// Adds runs with these numbers of rows. Sometimes it waits with the merge, as a relation
        /// does for a view.
        fn after(added: &[u64], waits: impl Fn(usize) -> bool) -> Self {
            let mut runs = Self::default();
            for (round, rows) in added.iter().enumerate() {
                let (rows, rewritten) = (*rows, 0);
                runs.sizes.push(RunSize { rows, rewritten });
                if !waits(round) {
                    runs.merge();
                }
            }
            assert_eq!(runs.rows(), added.iter().sum::<u64>());
            runs
        }
    }
    #[test]
    fn a_graph_that_grows_slowly_is_not_written_again_and_again() {
        for rows in [4_000, 100_000] {
            let runs = Runs::after(&vec![rows; 10_000], |_| false);
            let times = runs.written / runs.rows();
            assert!(times <= 30, "each row is written {times} times");
        }
    }
    #[test]
    fn few_rounds_leave_few_runs() {
        let mut added = vec![900_000, 90_000, 9_000];
        added.extend([1_000; 12]);
        for rounds in 1..=added.len() {
            let runs = Runs::after(&added[..rounds], |_| false);
            assert!(runs.sizes.len() <= 5, "{:?}", runs.sizes);
        }
    }
    /// Each large run has just more than four times the rows up to the next large one, and as many
    /// small runs as possible are between them.
    #[test]
    fn the_longest_list_that_is_not_merged_is_within_the_bound() {
        let small = RunSize {
            rows: 1,
            rewritten: 0,
        };
        // The newest first.
        let mut sizes = vec![small; 5];
        let mut rows = 16_385;
        for _ in 0..8 {
            let rewritten = RunSize::REWRITTEN;
            sizes.push(RunSize { rows, rewritten });
            sizes.extend([small; 4]);
            rows = 4 * (rows + 4) + 1;
        }
        sizes.reverse();
        let runs = Runs { sizes, written: 0 };
        assert_eq!((runs.sizes.len(), runs.rows()), (45, 358_054_105));
        assert_eq!(RunSize::worth_merging(&runs.sizes), None);
        runs.assert_few();
    }
    #[test]
    fn runs_of_any_size_stay_few_and_are_written_a_few_times() {
        for case in 0..300_u64 {
            let mut state = case + 1;
            let mut random = move || {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state
            };
            // Sizes of all magnitudes, growing, shrinking, or without an order.
            let mut added: Vec<_> = (0..1_000)
                .map(|_| {
                    let magnitude = random() % 24;
                    1 + random() % (1 << magnitude)
                })
                .collect();
            match case % 4 {
                0 => added.sort_unstable(),
                1 => added.sort_unstable_by(|one, other| other.cmp(one)),
                _ => {}
            }
            let every = 1 + case % 3 * 7;
            let runs = Runs::after(&added, |round| !(round as u64).is_multiple_of(every));
            let rows = runs.rows() as f64;
            // For each time that the rows double, and small runs count as larger ones.
            let most = 4.0 * (rows / 4096.0).log2() * rows + 4096.0 * 20.0 * 1_000.0;
            assert!(
                runs.written as f64 <= most,
                "{case}: {} rows for {rows}",
                runs.written
            );
        }
    }
}
