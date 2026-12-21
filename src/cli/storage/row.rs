//! Stored rows: one graph and one triple in the key order of an index.
use crate::cli::id::{GraphId, ID_BYTES, Id};
use redb::{Key, TypeName, Value};
use std::cmp::Ordering;

pub(super) const ROW_BYTES: usize = 4 * ID_BYTES;

/// Field order of one index. Every combination of bound fields is a prefix of
/// one of the three.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cli) enum Order {
    Spo,
    Pos,
    Osp,
}
impl Order {
    /// The index in which the bound fields of `pattern` come first. Rows of an
    /// unselective scan come grouped by predicate and object, which are the terms
    /// that rules join and that repeat most.
    pub fn covering(pattern: &[Option<Id>; 3]) -> Self {
        match pattern.map(|term| term.is_some()) {
            [true, true, _] | [true, false, false] => Self::Spo,
            [true, false, true] | [false, false, true] => Self::Osp,
            [false, true, _] | [false, false, false] => Self::Pos,
        }
    }
    const fn fields(self) -> [usize; 3] {
        match self {
            Self::Spo => [0, 1, 2],
            Self::Pos => [1, 2, 0],
            Self::Osp => [2, 0, 1],
        }
    }
}

/// A row as stored: byte order is the order of its fields.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(in crate::cli) struct RowKey([u8; ROW_BYTES]);
impl RowKey {
    pub fn new(order: Order, graph: GraphId, triple: [Id; 3]) -> Self {
        let fields = order.fields().map(|field| triple[field]);
        Self::pack(graph, fields)
    }
    fn pack(graph: GraphId, fields: [Id; 3]) -> Self {
        let mut bytes = [0; ROW_BYTES];
        let values = [graph.to_bytes()]
            .into_iter()
            .chain(fields.map(Id::to_bytes));
        for (slot, value) in bytes.as_chunks_mut::<ID_BYTES>().0.iter_mut().zip(values) {
            *slot = value;
        }
        Self(bytes)
    }
    pub const fn bytes(&self) -> &[u8; ROW_BYTES] {
        &self.0
    }
    pub const fn from_array(bytes: &[u8; ROW_BYTES]) -> Self {
        Self(*bytes)
    }
    fn field(&self, index: usize) -> [u8; ID_BYTES] {
        std::array::from_fn(|i| self.0[index * ID_BYTES + i])
    }
    /// The same row in the key order of another index.
    pub fn reordered(&self, from: Order, to: Order) -> Self {
        Self::new(to, GraphId::from_bytes(self.field(0)), self.triple(from))
    }
    pub fn triple(&self, order: Order) -> [Id; 3] {
        let mut triple = [Id::MIN; 3];
        for (index, field) in order.fields().into_iter().enumerate() {
            triple[field] = Id::from_bytes(self.field(index + 1));
        }
        triple
    }
}
impl Value for RowKey {
    type SelfType<'a> = Self;
    type AsBytes<'a> = &'a [u8; ROW_BYTES];
    fn fixed_width() -> Option<usize> {
        Some(ROW_BYTES)
    }
    fn from_bytes<'a>(data: &'a [u8]) -> Self
    where
        Self: 'a,
    {
        Self(data.try_into().expect("a stored row has a fixed width"))
    }
    fn as_bytes<'a, 'b: 'a>(value: &'a Self) -> &'a [u8; ROW_BYTES]
    where
        Self: 'b,
    {
        &value.0
    }
    fn type_name() -> TypeName {
        TypeName::new("inference-engine::row")
    }
}
impl Key for RowKey {
    fn compare(left: &[u8], right: &[u8]) -> Ordering {
        left.cmp(right)
    }
}

/// Position of a row in the order of insertion into the scratch store.
///
/// Rows are never changed or removed, so the rows below a position are an
/// immutable view of the store at the time it had that many rows.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::cli) struct Position(u64);
impl Position {
    pub const START: Self = Self(0);
    pub const fn number(self) -> u64 {
        self.0
    }
    /// The position with this number, which must be that of a stored row or an end.
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
    /// The next position, or `None` when the stored width cannot hold it.
    pub fn next(self) -> Option<Self> {
        (self.0 < (1 << (ID_BYTES * 8)) - 1).then(|| Self(self.0 + 1))
    }
}
impl Position {
    fn to_bytes(self) -> [u8; ID_BYTES] {
        let [_, _, _, bytes @ ..] = self.0.to_be_bytes();
        bytes
    }
    fn from_bytes(bytes: [u8; ID_BYTES]) -> Self {
        let [a, b, c, d, e] = bytes;
        Self(u64::from_be_bytes([0, 0, 0, a, b, c, d, e]))
    }
}

/// Stores a type through its fixed-width big-endian form, in numeric order.
macro_rules! stored_as_bytes {
    ($type:ty, $name:literal) => {
        impl Value for $type {
            type SelfType<'a> = Self;
            type AsBytes<'a> = [u8; ID_BYTES];
            fn fixed_width() -> Option<usize> {
                Some(ID_BYTES)
            }
            fn from_bytes<'a>(data: &'a [u8]) -> Self
            where
                Self: 'a,
            {
                Self::from_bytes(data.try_into().expect("a stored number has a fixed width"))
            }
            fn as_bytes<'a, 'b: 'a>(value: &'a Self) -> [u8; ID_BYTES]
            where
                Self: 'b,
            {
                value.to_bytes()
            }
            fn type_name() -> TypeName {
                TypeName::new(concat!("inference-engine::", $name))
            }
        }
        impl Key for $type {
            fn compare(left: &[u8], right: &[u8]) -> Ordering {
                left.cmp(right)
            }
        }
    };
}
stored_as_bytes!(Position, "position");
stored_as_bytes!(Id, "term");
stored_as_bytes!(GraphId, "graph");

/// The rows that match one triple pattern in one graph: a range of one index.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) struct Selection {
    pub order: Order,
    pub first: RowKey,
    pub last: RowKey,
    /// Whether the pattern has at least two terms, so that few rows match.
    pub selective: bool,
}
impl Selection {
    pub fn new(graph: GraphId, pattern: [Option<Id>; 3]) -> Self {
        let order = Order::covering(&pattern);
        let bound = |default| {
            let fields = order
                .fields()
                .map(|field| pattern[field].unwrap_or(default));
            RowKey::pack(graph, fields)
        };
        Self {
            order,
            first: bound(Id::MIN),
            last: bound(Id::MAX),
            selective: pattern.iter().flatten().count() > 1,
        }
    }
}
