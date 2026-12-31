//! Leaves out rows that were derived just before.
use super::super::key::Key;

/// Rows seen lately; rules derive the same row many times in a row.
pub(super) struct Seen {
    // bounded: at most `Seen::MOST` slots.
    slots: Box<[Key]>,
}
impl Seen {
    const MOST: u64 = 1 << 15;
    pub fn new(rows: u64) -> Self {
        let slots = (4 * rows).next_power_of_two().clamp(256, Self::MOST);
        Self {
            slots: vec![Key::MAX; slots as usize].into(),
        }
    }
    pub fn is_new(&mut self, key: Key) -> bool {
        let slot = &mut self.slots[key.slot(self.slots.len())];
        std::mem::replace(slot, key) != key
    }
}
