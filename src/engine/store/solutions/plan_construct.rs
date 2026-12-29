//! `CONSTRUCT`, and to what new terms belong.
use super::{
    plan::{Calculation, Node, Operand},
    slot::{Slot, Slots},
};

/// The triples that a `CONSTRUCT` makes of each solution.
// bounded: as everything here, by the text of one query.
#[derive(Debug, Default)]
pub(super) struct Template {
    pub triples: Vec<[Node; 3]>,
    /// Its blank nodes, and the triple terms with something open in them.
    pub calculated: Vec<(Calculation, Slot)>,
}
impl Template {
    /// The variables that the triples have.
    pub fn read(&self) -> Slots {
        let nodes = self.triples.iter().flatten();
        nodes.filter_map(|node| node.slot()).collect()
    }
}

/// What tells solutions apart for which an expression makes new terms.
///
/// A new term belongs to the values of the start, to those of the solution, and to a number that
/// counts the solutions of a start that are equal. So the same solutions get the same terms again
/// when the query runs once more, however many other ones there are then.
#[derive(Clone, Debug)]
pub(super) struct Naming {
    /// The columns of the starts. They have the values also where the query dropped them.
    pub columns: Slots,
    pub variables: Slots,
    /// The column for the number. The first one of equal solutions has none.
    pub number: Slot,
    /// It tells them apart from the solutions of other parts of the query with the same values.
    pub place: usize,
}
impl Naming {
    fn outside(&self) -> impl Iterator<Item = Slot> {
        self.columns.iter().filter_map(|slot| slot.outside())
    }
    pub fn solution(&self) -> Vec<Operand> {
        let all = self.outside().chain(self.variables.iter().copied());
        all.chain([self.number]).map(Operand::Variable).collect()
    }
    /// How many columns it adds to the solutions.
    pub fn added(&self) -> usize {
        self.columns.len() + 1
    }
}
