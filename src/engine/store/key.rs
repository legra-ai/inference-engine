//! Rows as integers whose order is the key order of an index.
use crate::engine::id::{CLASS_BITS, Id};
use sort_governor::ColumnRow;
use std::ops::{Bound, RangeBounds};

const FIELD_BITS: u32 = 40;
const FIELD_MASK: u128 = (1 << FIELD_BITS) - 1;

/// Field order of a run. `Pos` is the primary order. The others are copies that a
/// run gets when something looks its rows up that way.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Order {
    Pos,
    Pso,
    Spo,
    Osp,
}
impl Order {
    /// The positions of a triple in this order.
    pub const fn fields(self) -> [usize; 3] {
        match self {
            Self::Pos => [1, 2, 0],
            Self::Pso => [1, 0, 2],
            Self::Spo => [0, 1, 2],
            Self::Osp => [2, 0, 1],
        }
    }
    /// The order in which the bound terms of a pattern come first.
    pub fn covering(pattern: &[Option<Id>; 3]) -> Self {
        match pattern.map(|term| term.is_some()) {
            [true, true, _] => Self::Pso,
            [true, false, false] => Self::Spo,
            [_, false, true] => Self::Osp,
            [false, _, _] => Self::Pos,
        }
    }
    /// The rows of a pattern that this order covers.
    pub fn range(self, pattern: &[Option<Id>; 3]) -> KeyRange {
        let bound = self.fields().map(|field| pattern[field]);
        let bound: Vec<_> = bound.iter().map_while(|t| t.map(Id::number)).collect();
        KeyRange::prefix(&bound)
    }
}

/// Three 40-bit identifiers in the field order of an index.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key(u128);
impl Key {
    pub const MIN: Self = Self(0);
    pub const MAX: Self = Self(u128::MAX);

    pub fn new(order: Order, triple: [Id; 3]) -> Self {
        Self::pack(order.fields().map(|field| triple[field].number()))
    }
    pub const fn pack([a, b, c]: [u64; 3]) -> Self {
        Self(((a as u128) << (2 * FIELD_BITS)) | ((b as u128) << FIELD_BITS) | c as u128)
    }
    pub const fn number(self) -> u128 {
        self.0
    }
    pub const fn fields(self) -> [u64; 3] {
        [
            (self.0 >> (2 * FIELD_BITS)) as u64,
            ((self.0 >> FIELD_BITS) & FIELD_MASK) as u64,
            (self.0 & FIELD_MASK) as u64,
        ]
    }
    pub fn triple(self, order: Order) -> [Id; 3] {
        let mut triple = [Id::MIN; 3];
        for (field, number) in order.fields().into_iter().zip(self.fields()) {
            triple[field] = Id::from_number(number);
        }
        triple
    }
    /// A place for this key in a table with a power of two slots.
    pub const fn slot(self, slots: usize) -> usize {
        let mixed = (self.0 as u64 ^ (self.0 >> 64) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        (mixed >> 32) as usize & (slots - 1)
    }
}
/// The classes of terms compress better apart from their ordinals.
impl ColumnRow<5> for Key {
    fn columns(&self) -> [u64; 5] {
        let [a, b, c] = self.fields();
        let class = (1 << CLASS_BITS) - 1;
        [a, b >> CLASS_BITS, b & class, c >> CLASS_BITS, c & class]
    }
    fn from_columns([a, b, b_class, c, c_class]: [u64; 5]) -> Self {
        Self::pack([a, b << CLASS_BITS | b_class, c << CLASS_BITS | c_class])
    }
}

/// Every key from the first to the last, both included.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct KeyRange {
    pub first: Key,
    pub last: Key,
}
impl KeyRange {
    pub const ALL: Self = Self {
        first: Key::MIN,
        last: Key::MAX,
    };
    /// The keys that start with these fields.
    pub fn prefix(fields: &[u64]) -> Self {
        let bound = |default: u64| {
            let mut all = [default; 3];
            all[..fields.len()].copy_from_slice(fields);
            Key::pack(all)
        };
        Self {
            first: bound(0),
            last: bound((1 << FIELD_BITS) - 1),
        }
    }
}
impl RangeBounds<Key> for KeyRange {
    fn start_bound(&self) -> Bound<&Key> {
        Bound::Included(&self.first)
    }
    fn end_bound(&self) -> Bound<&Key> {
        Bound::Included(&self.last)
    }
}
