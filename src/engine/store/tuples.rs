//! Rows of relations that only a program knows, such as what is inside a `NOT`.
//!
//! They have the form of the rows of a graph, so they are sorted, joined and spilled in the
//! same way: first the relation, and then a name for the values. Up to two values are their
//! own name. More of them have one that is made from the values, so that every worker gives
//! the same values the same name without asking the others.
use super::key::Key;
use crate::engine::id::Id;
use std::hash::{BuildHasher, RandomState};

/// See [`TupleNames::kept`].
pub(super) type KeptRow = [u64; 5];

/// Gives names to values. A name is the same within one process only.
///
/// The names of more than two values are 80 bits of two keyed hashes. The input cannot choose
/// values with the same name, and the dictionary tells terms apart in the same way.
pub(super) struct TupleNames([RandomState; 2]);
impl TupleNames {
    /// Bits of one field of a [`Key`].
    const FIELD: u32 = 40;
    /// Up to so many values are their own name.
    pub const PLAIN: usize = 2;

    pub fn new() -> Self {
        Self([RandomState::new(), RandomState::new()])
    }
    pub fn name(&self, values: &[Id]) -> [u64; Self::PLAIN] {
        match values {
            [] => [0, 0],
            [one] => [one.number(), 0],
            [one, two] => [one.number(), two.number()],
            more => {
                let hash =
                    |hasher: &RandomState| hasher.hash_one(more) >> (u64::BITS - Self::FIELD);
                self.0.each_ref().map(hash)
            }
        }
    }
    /// Rows that keep some values, so that they can be read again: a number, the name, and
    /// each value with its place from 1 on. Values that are their own name have one row, with
    /// place 0.
    pub fn kept(&self, number: usize, values: &[Id], rows: &mut Vec<KeptRow>) {
        let number = number as u64;
        let [first, second] = self.name(values);
        if values.len() <= Self::PLAIN {
            rows.push([number, first, second, 0, 0]);
            return;
        }
        let values = values.iter().zip(1..);
        rows.extend(values.map(|(value, place)| [number, first, second, place, value.number()]));
    }
    /// The row of a relation of the program.
    pub fn row(&self, relation: usize, values: &[Id]) -> Key {
        let [first, second] = self.name(values);
        Key::pack([relation as u64, first, second])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::id::TermClass;

    #[test]
    fn a_name_depends_on_every_value_and_its_place() {
        let names = TupleNames::new();
        let id = |number| Id::new(number, TermClass::Iri).unwrap();
        let [a, b, c] = [1, 2, 3].map(id);
        let all: std::collections::BTreeSet<_> = [
            vec![],
            vec![a],
            vec![a, b],
            vec![b, a],
            vec![a, b, c],
            vec![a, c, b],
            vec![a, b, c, c],
        ]
        .iter()
        .map(|values| names.row(1, values).number())
        .collect();
        assert_eq!(all.len(), 7);
        assert_eq!(names.row(1, &[a, b, c]), names.row(1, &[a, b, c]));
        assert_ne!(names.row(1, &[a, b, c]), names.row(2, &[a, b, c]));
        // Every value fits in a field, so that reading a row gives back what was written.
        assert!(names.name(&[a, b, c]).iter().all(|part| *part < 1 << 40));
    }
}
