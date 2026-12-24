//! Patterns over the variables of one rule.
use super::Relation;

/// The values of the variables of a rule, as far as they are known.
// bounded: one per variable of a finite rule.
pub(crate) type Bindings<T> = Box<[Option<T>]>;

/// One position of an atom.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Slot<T> {
    Constant(T),
    /// Position of the variable among those of its rule.
    Variable(usize),
}
impl<T> Slot<T> {
    pub const fn is_known(&self, known: &[bool]) -> bool {
        match self {
            Self::Constant(_) => true,
            Self::Variable(variable) => known[*variable],
        }
    }
}

/// A relation and what each of its positions has to be.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Atom<T> {
    pub relation: Relation,
    // bounded: the positions of the relation.
    pub slots: Vec<Slot<T>>,
}
impl<T> Atom<T> {
    /// The positions of an atom whose relation has this arity.
    pub fn fields<const N: usize>(&self) -> &[Slot<T>; N] {
        let fields = self.slots.as_slice().try_into();
        fields.expect("compiling a rule checks the arity of its relations")
    }
    /// Count the positions with a value, when some variables are known.
    pub fn bound(&self, known: &[bool]) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.is_known(known))
            .count()
    }
    /// Whether a known variable, or no variable at all, limits the matching rows.
    pub fn is_joined(&self, known: &[bool]) -> bool {
        let mut variables = self.slots.iter().filter_map(|slot| match slot {
            Slot::Constant(_) => None,
            Slot::Variable(variable) => Some(known[*variable]),
        });
        // Without a variable the atom is one row, to look up.
        variables.clone().next().is_none() || variables.any(|known| known)
    }
    /// Mark the variables of this atom as known.
    pub fn learn(&self, known: &mut [bool]) {
        for slot in &self.slots {
            if let Slot::Variable(variable) = slot {
                known[*variable] = true;
            }
        }
    }
}
impl<T: Clone + Eq> Atom<T> {
    /// What a matching row must have, as far as it is known.
    pub fn probe<const N: usize>(&self, bindings: &Bindings<T>) -> [Option<T>; N] {
        self.fields().each_ref().map(|slot| match slot {
            Slot::Constant(value) => Some(value.clone()),
            Slot::Variable(variable) => bindings[*variable].clone(),
        })
    }
    /// The row that a match of the whole rule has here.
    pub fn ground<const N: usize>(&self, bindings: &Bindings<T>) -> [T; N] {
        self.probe(bindings)
            .map(|value| value.expect("a checked rule binds every variable that it uses"))
    }
    /// The bindings with the values of a row, unless the row does not match.
    pub fn bind(&self, row: &[T], mut bindings: Bindings<T>) -> Option<Bindings<T>> {
        for (slot, term) in self.slots.iter().zip(row) {
            let expected = match slot {
                Slot::Constant(value) => value,
                Slot::Variable(variable) => bindings[*variable].get_or_insert_with(|| term.clone()),
            };
            if expected != term {
                return None;
            }
        }
        Some(bindings)
    }
}
