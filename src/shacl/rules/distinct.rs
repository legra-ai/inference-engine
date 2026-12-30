//! Parts of rules that are there only once.
use std::{collections::HashSet, hash::Hash};

/// A list without the parts that are the same as an earlier one.
pub(super) trait Distinct {
    fn distinct(self) -> Self;
}
impl<T: Clone + Eq + Hash> Distinct for Vec<T> {
    fn distinct(mut self) -> Self {
        // bounded: as the list itself.
        let mut seen = HashSet::with_capacity(self.len());
        self.retain(|part| seen.insert(part.clone()));
        self
    }
}
