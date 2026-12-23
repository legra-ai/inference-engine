//! Which rows give candidates, in parts for the workers.
use super::{
    super::{derive::Bounds, run::Run},
    classes::Classes,
};
use std::{
    ops::{Bound, Range},
    sync::Arc,
};

/// Each member of a class is a candidate for a list.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Drive {
    pub class: u32,
    pub list: u32,
}
/// Classes to read, and the lists that they are read for.
pub(super) struct Drives {
    pub runs: Vec<Arc<Run>>,
    /// Classes of each list that need not be asked for, since that is what was read.
    pub done: usize,
    // bounded: one per member of the lists that are kept.
    all: Vec<Drive>,
    /// Rows of each class in the runs.
    // bounded: the members of the lists that are kept.
    rows: Vec<u64>,
}
impl Drives {
    pub const fn new(runs: Vec<Arc<Run>>, done: usize) -> Self {
        Self {
            runs,
            done,
            all: Vec::new(),
            rows: Vec::new(),
        }
    }
    pub fn add(&mut self, drive: Drive) {
        self.all.push(drive);
    }
    /// All were added, and the classes have so many rows.
    pub fn finish(&mut self, rows: Vec<u64>) {
        self.all.sort_unstable();
        self.rows = rows;
    }
    /// Those of one part.
    pub fn of(&self, part: &Part) -> &[Drive] {
        &self.all[part.drives.clone()]
    }
    /// All parts, a batch for each task.
    pub const fn batches<'a>(&'a self, classes: &'a Classes) -> Batches<'a> {
        Batches {
            drives: self,
            classes,
            next: 0,
            parts: Vec::new(),
        }
    }
}

/// Some members of a class in one run.
pub(super) struct Part {
    /// The place of the run.
    pub run: usize,
    pub range: Bounds,
    pub class: u32,
    drives: Range<usize>,
    /// About how many candidates it gives.
    candidates: u64,
}
pub(super) struct Batches<'a> {
    drives: &'a Drives,
    classes: &'a Classes,
    /// The first drive of the next class.
    next: usize,
    /// Parts of the last class, in reverse.
    // bounded: one per run and `Batches::CANDIDATES` candidates of one class.
    parts: Vec<Part>,
}
impl Batches<'_> {
    /// Candidates that are worth a task. Fewer would leave candidates apart that can be
    /// looked up together. Tests have several parts of one class.
    const CANDIDATES: u64 = if cfg!(test) { 1 << 10 } else { 1 << 18 };
    const PARTS: usize = 1 << 13;

    /// Divide the rows of the next class. `false` if there is none.
    fn divide(&mut self) -> bool {
        let rest = &self.drives.all[self.next..];
        let Some(Drive { class, .. }) = rest.first().copied() else {
            return false;
        };
        let lists = rest.partition_point(|drive| drive.class == class);
        let drives = self.next..self.next + lists;
        self.next = drives.end;
        let range = self.classes.range(class);
        let all = self.drives.rows[class as usize];
        let most = (Self::CANDIDATES / lists as u64).max(1);
        for (run, rows) in self.drives.runs.iter().enumerate() {
            if rows.keys.estimate(range) == 0 {
                continue;
            }
            let ranges = if all > most {
                rows.keys.split(range, most)
            } else {
                vec![(Bound::Included(range.first), Bound::Included(range.last))]
            };
            let candidates = all.min(most) * lists as u64;
            self.parts.extend(ranges.into_iter().map(|range| Part {
                run,
                range,
                class,
                drives: drives.clone(),
                candidates,
            }));
        }
        self.parts.reverse();
        true
    }
}
impl Iterator for Batches<'_> {
    type Item = Vec<Part>;
    fn next(&mut self) -> Option<Vec<Part>> {
        // bounded: `Batches::PARTS`.
        let mut batch = Vec::new();
        let mut candidates = 0;
        while candidates < Self::CANDIDATES && batch.len() < Self::PARTS {
            match self.parts.pop() {
                Some(part) => {
                    candidates += part.candidates;
                    batch.push(part);
                }
                None if self.divide() => {}
                None => break,
            }
        }
        (!batch.is_empty()).then_some(batch)
    }
}
