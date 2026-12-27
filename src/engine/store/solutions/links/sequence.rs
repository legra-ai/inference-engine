//! In which order the triples of a pattern are looked up.
use super::super::{
    evaluation::Evaluation,
    frame::Frame,
    plan::{Constant, Link, Node},
    slot::{Slot, Slots},
};
use crate::engine::store::key::{KeyRange, Order};

/// A position of a triple, for solutions with some variables.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Position {
    Value(u64),
    /// A column has it.
    Bound(Slot),
    Open(Slot),
}
impl Position {
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Open(_))
    }
    pub const fn is_bound(self) -> bool {
        matches!(self, Self::Bound(_))
    }
}

/// How much work a link is, the least first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Cost {
    /// Whether it has nothing in common with the solutions so far.
    pub is_apart: bool,
    /// Whether whole relations are read, and not only what one node has.
    is_scan: bool,
    rows: u64,
}
impl Evaluation {
    pub(super) fn position(&self, frame: &Frame, node: Node, bound: &Slots) -> Position {
        match node {
            Node::Constant(Constant(place)) => Position::Value(self.terms[place]),
            Node::Slot(slot) if bound.contains(&slot) => Position::Bound(slot),
            Node::Slot(slot) => match frame.fixed.get(&slot) {
                Some(value) => Position::Value(*value),
                None => Position::Open(slot),
            },
        }
    }
    /// The next link for solutions with some columns. `None` for one that has to wait.
    fn cost(&self, frame: &Frame, link: &Link, bound: &Slots) -> Option<Cost> {
        let positions = |nodes: &[Node; 3]| nodes.map(|node| self.position(frame, node, bound));
        Some(match link {
            Link::Triple(nodes) => {
                let nodes = positions(nodes);
                let [subject, predicate, object] = nodes;
                let known = [predicate, object].map(|position| match position {
                    Position::Value(value) => Some(value),
                    _ => None,
                });
                let range = match known {
                    [Some(p), Some(o)] => KeyRange::prefix(&[p, o]),
                    [Some(p), None] => KeyRange::prefix(&[p]),
                    _ => KeyRange::ALL,
                };
                Cost {
                    is_apart: !nodes.iter().any(|node| node.is_bound()),
                    is_scan: subject.is_open() && !object.is_bound(),
                    rows: self.runs.iter().map(|run| run.keys.estimate(range)).sum(),
                }
            }
            Link::Walk { from, to, .. } => {
                let ends = [from, to].map(|node| self.position(frame, *node, bound));
                Cost {
                    is_apart: !ends.iter().any(|end| end.is_bound()),
                    is_scan: ends.iter().all(|end| end.is_open()),
                    rows: u64::MAX,
                }
            }
            Link::Quoted(term, _) => {
                if !bound.contains(term) {
                    return None;
                }
                Cost {
                    is_apart: false,
                    is_scan: false,
                    rows: 0,
                }
            }
            Link::Alternatives(parts) => {
                // The parts say more about it than their sum.
                let first = parts.iter().map(|part| {
                    let costs = part.iter();
                    costs.filter_map(|link| self.cost(frame, link, bound)).min()
                });
                let most = first.flatten().max()?;
                Cost {
                    rows: most.rows.saturating_mul(2),
                    ..most
                }
            }
        })
    }
    /// The place of the link that comes next, and whether it has nothing in common with the
    /// solutions so far.
    pub(super) fn next_link(
        &self,
        frame: &Frame,
        links: &[&Link],
        bound: &Slots,
    ) -> Option<(usize, bool)> {
        let costs = links.iter().enumerate();
        let costs = costs.filter_map(|(place, link)| {
            let cost = self.cost(frame, link, bound)?;
            Some((cost, place))
        });
        costs.min().map(|(cost, place)| (place, cost.is_apart))
    }
    /// The columns that the solutions have to be sorted by for a link.
    pub(super) fn looked_up(&self, frame: &Frame, link: &Link, bound: &Slots) -> Vec<Slot> {
        match link {
            Link::Triple(nodes) => {
                let nodes = nodes.map(|node| self.position(frame, node, bound));
                Looked::of(nodes).columns()
            }
            Link::Walk { from, to, .. } => {
                let ends = [from, to].map(|node| self.position(frame, *node, bound));
                let bound = ends.iter().find_map(|end| match end {
                    Position::Bound(slot) => Some(*slot),
                    _ => None,
                });
                bound.into_iter().collect()
            }
            Link::Quoted(term, _) => vec![*term],
            Link::Alternatives(_) => Vec::new(),
        }
    }
}

/// How the statements of a triple pattern are found.
#[derive(Clone, Copy, Debug)]
pub(super) struct Looked {
    pub order: Order,
    /// The positions in that order. The known ones come first.
    pub fields: [Position; 3],
}
impl Looked {
    pub fn of(nodes: [Position; 3]) -> Self {
        let order = match nodes.map(|node| !node.is_open()) {
            [true, true, false] => Order::Pso,
            [true, false, false] => Order::Spo,
            [_, false, true] => Order::Osp,
            _ => Order::Pos,
        };
        Self {
            order,
            fields: order.fields().map(|field| nodes[field]),
        }
    }
    pub fn known(&self) -> &[Position] {
        let count = self.fields.iter().take_while(|field| !field.is_open());
        &self.fields[..count.count()]
    }
    /// The columns that have the known ones.
    pub fn columns(&self) -> Vec<Slot> {
        // bounded: three.
        let mut columns = Vec::new();
        for field in self.known() {
            if let Position::Bound(slot) = field
                && !columns.contains(slot)
            {
                columns.push(*slot);
            }
        }
        columns
    }
}
