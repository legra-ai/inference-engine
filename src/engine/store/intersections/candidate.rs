//! Things that may be members of an intersection.
use super::super::key::Key;

/// A class that is asked for, a thing, and the list. Their order is that of the rows that
/// say so.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Candidate(u128);
impl Candidate {
    const LIST_BITS: u32 = 32;
    const THING_BITS: u32 = 40;

    /// `class` is the place among the sorted classes of all lists.
    pub const fn new(class: u32, thing: u64, list: u32) -> Self {
        let class = (class as u128) << (Self::THING_BITS + Self::LIST_BITS);
        Self(class | (thing as u128) << Self::LIST_BITS | list as u128)
    }
    pub const fn class(self) -> u32 {
        (self.0 >> (Self::THING_BITS + Self::LIST_BITS)) as u32
    }
    pub const fn thing(self) -> u64 {
        (self.0 >> Self::LIST_BITS) as u64 & ((1 << Self::THING_BITS) - 1)
    }
    pub const fn list(self) -> u32 {
        self.0 as u32
    }
    /// The same thing and list, for another class.
    pub const fn of_class(self, class: u32) -> Self {
        Self::new(class, self.thing(), self.list())
    }
}

/// Which of some sorted candidates have a row.
pub(super) struct Found(
    // bounded: one for each candidate that a worker has.
    Vec<bool>,
);
impl Found {
    pub fn none(candidates: usize) -> Self {
        Self(vec![false; candidates])
    }
    pub fn has(&self, place: usize) -> bool {
        self.0[place]
    }
    /// Look for the candidates from `start` on in some sorted rows, of which the first is not
    /// before the first candidate. Returns the place of the first candidate after all rows.
    pub fn look(
        &mut self,
        candidates: &[Candidate],
        start: usize,
        rows: &[Key],
        key: impl Fn(Candidate) -> Key,
    ) -> usize {
        let mut next = 0;
        for (place, candidate) in candidates.iter().enumerate().skip(start) {
            let wanted = key(*candidate);
            while rows.get(next).is_some_and(|row| *row < wanted) {
                next += 1;
            }
            match rows.get(next) {
                Some(row) => self.0[place] |= *row == wanted,
                None => return place,
            }
        }
        candidates.len()
    }
}
