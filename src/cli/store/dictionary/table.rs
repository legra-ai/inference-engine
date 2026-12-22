//! The terms that were added last, by the hash of their text.
use super::TextHash;

/// An open-addressing table of ordinals with one byte of each hash.
#[derive(Clone)]
pub(super) struct Table {
    // bounded: the index part of the budget; see `Dictionary::quota`.
    tags: Box<[u8]>,
    ordinals: Box<[u32]>,
    /// The second hash of each term, when the dictionary is external.
    checks: Option<Box<[u64]>>,
    /// Ordinals are stored relative to this one.
    pub base: u64,
    pub count: usize,
}
impl Table {
    pub const SMALLEST: usize = 1 << 10;
    const SLOT_BYTES: u64 = 5;
    pub const CHECKED_SLOT_BYTES: u64 = 13;
    pub fn new(slots: usize, base: u64, checked: bool) -> Self {
        Self {
            tags: vec![0; slots].into(),
            ordinals: vec![0; slots].into(),
            checks: checked.then(|| vec![0; slots].into()),
            base,
            count: 0,
        }
    }
    pub const fn bytes(&self) -> u64 {
        let slot = if self.checks.is_some() {
            Self::CHECKED_SLOT_BYTES
        } else {
            Self::SLOT_BYTES
        };
        self.tags.len() as u64 * slot
    }
    pub fn is_full(&self) -> bool {
        self.count * 5 >= self.tags.len() * 4
    }
    const fn slot(&self, hash: TextHash) -> usize {
        // Other bits than the tag has.
        hash.0 as usize & (self.tags.len() - 1)
    }
    pub fn slots(&self) -> usize {
        self.tags.len()
    }
    /// Whether a term is found without its text.
    pub const fn is_checked(&self) -> bool {
        self.checks.is_some()
    }
    /// The ordinal of the next term.
    pub const fn next(&self) -> u64 {
        self.base + self.count as u64
    }
    /// Terms that can still be added.
    pub const fn room(&self) -> usize {
        (self.tags.len() / 5 * 4).saturating_sub(self.count)
    }
    pub fn insert(&mut self, hash: TextHash, check: u64, ordinal: u64) {
        let mut slot = self.slot(hash);
        while self.tags[slot] != 0 {
            slot = (slot + 1) & (self.tags.len() - 1);
        }
        self.tags[slot] = hash.tag();
        self.ordinals[slot] = (ordinal - self.base) as u32;
        if let Some(checks) = &mut self.checks {
            checks[slot] = check;
        }
        self.count += 1;
    }
    /// The ordinals of all terms that can have this hash. `check` is used only if the
    /// table has second hashes.
    pub fn find(&self, hash: TextHash, check: u64) -> impl Iterator<Item = u64> {
        let mut slot = self.slot(hash);
        std::iter::from_fn(move || {
            loop {
                let (tag, at) = (self.tags[slot], slot);
                if tag == 0 {
                    return None;
                }
                slot = (slot + 1) & (self.tags.len() - 1);
                let checked = self.checks.as_ref().is_none_or(|c| c[at] == check);
                if tag == hash.tag() && checked {
                    return Some(self.base + u64::from(self.ordinals[at]));
                }
            }
        })
    }
}
