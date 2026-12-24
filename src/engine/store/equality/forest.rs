//! Finds which terms are equal, for as many as fit in memory.
use super::Ranks;
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
};

/// Spreads identifiers, which are numbers that nobody can choose.
#[derive(Default)]
pub(super) struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }
    fn write_u64(&mut self, number: u64) {
        let mixed = (self.0 ^ number).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ (mixed >> 32);
    }
}
pub(super) type IdMap<T> = HashMap<u64, T, BuildHasherDefault<IdHasher>>;

/// Trees of equal terms. The root of each is the representative.
pub(super) struct Forest<'a> {
    ranks: &'a Ranks,
    // bounded: `limit` terms.
    parents: IdMap<u64>,
    limit: usize,
}
impl<'a> Forest<'a> {
    pub fn new(ranks: &'a Ranks, limit: usize) -> Self {
        Self {
            ranks,
            parents: IdMap::default(),
            limit,
        }
    }
    /// The representative of a term, which is the term itself if it is not known.
    pub fn find(&mut self, mut term: u64) -> u64 {
        loop {
            let Some(parent) = self.parents.get(&term).copied() else {
                return term;
            };
            let next = self.parents[&parent];
            if next == parent {
                return parent;
            }
            // Later searches take half as many steps.
            self.parents.insert(term, next);
            term = next;
        }
    }
    /// Make two terms equal. `false` if there is no room for them.
    pub fn join(&mut self, a: u64, b: u64) -> bool {
        let new = |term| usize::from(!self.parents.contains_key(term));
        if self.parents.len() + new(&a) + new(&b) > self.limit {
            return false;
        }
        for term in [a, b] {
            self.parents.entry(term).or_insert(term);
        }
        let [root, other] = self.ranks.first(self.find(a), self.find(b));
        self.parents.insert(other, root);
        true
    }
    /// Every term that is not its own representative, with that.
    pub fn renames(&mut self) -> impl Iterator<Item = [u64; 2]> + '_ {
        // bounded: `limit` terms.
        let terms: Vec<u64> = self.parents.keys().copied().collect();
        let renames = terms.into_iter().map(|term| [term, self.find(term)]);
        renames.filter(|[term, root]| term != root)
    }
}
