//! A query as its evaluation needs it: names are numbers, terms that it names have places in a
//! list, and a group is a list of steps.
use super::{
    plan_construct::{Naming, Template},
    plan_grouping::Grouping,
    slot::{Slot, Slots},
};
use crate::{
    expressions::Expression,
    sparql_syntax::{Path, Variable},
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::sync::Arc;

/// The place of a term in [`Plan::terms`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Constant(pub usize);

// bounded: as everything here, by the text of one query.
#[derive(Debug, Default)]
pub(super) struct Plan {
    pub select: Select,
    pub terms: Vec<Term>,
    /// The properties of paths.
    pub properties: Vec<Iri<String>>,
    /// The variables that have another value for each start, in the order of its columns.
    pub columns: Vec<Slot>,
    /// Those that always have the same value from outside.
    pub fixed: Vec<(Slot, Constant)>,
    /// The datatypes that calculated values can have, unless a term here or in the data names
    /// them.
    pub datatypes: Vec<&'static str>,
    /// Whether it asks what the input alone has.
    pub reads_input: bool,
    /// Of a `CONSTRUCT`.
    pub template: Template,
}

/// A `SELECT`, also one inside of a query, or what `ASK` has of one.
#[derive(Debug, Default)]
pub(super) struct Select {
    pub group: Arc<Group>,
    /// `GROUP BY` and the aggregates.
    pub grouping: Option<Grouping>,
    pub having: Vec<Calculation>,
    /// `VALUES` after the pattern.
    pub table: Option<Table>,
    /// The expressions of `SELECT`, in order.
    pub calculated: Vec<(Calculation, Slot)>,
    /// What it asks for. Nothing for `ASK`.
    pub projection: Vec<(Variable, Slot)>,
    /// `ORDER BY`, and the expressions in it.
    pub order: Vec<SortKey>,
    pub ordered_by: Vec<(Calculation, Slot)>,
    /// `DISTINCT`
    pub is_distinct: bool,
    /// `OFFSET` and `LIMIT`
    pub slice: Option<Slice>,
}
/// Which solutions of each start are left.
#[derive(Clone, Copy, Debug)]
pub(super) struct Slice {
    pub offset: u64,
    pub limit: u64,
}
impl Slice {
    /// Whether a solution is left that has so many before it.
    pub const fn has(self, before: u64) -> bool {
        before >= self.offset && before - self.offset < self.limit
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct SortKey {
    pub slot: Slot,
    pub descending: bool,
}
impl Select {
    /// The variables that its solutions can have.
    pub fn projected(&self) -> Slots {
        self.projection.iter().map(|(_, slot)| *slot).collect()
    }
    /// Every variable that stands somewhere in it.
    pub fn mentioned(&self) -> Slots {
        let mut mentioned = &self.projected() | &self.group.mentioned;
        let calculated = self.calculated.iter().chain(&self.ordered_by);
        for value in calculated.map(|(value, _)| value).chain(&self.having) {
            mentioned.append(&mut value.mentioned());
        }
        mentioned.extend(self.order.iter().map(|key| key.slot));
        mentioned.extend(self.grouping.iter().flat_map(Grouping::mentioned));
        mentioned.extend(self.table.iter().flat_map(|table| &table.columns));
        mentioned
    }
}

/// The solutions of a group: one step after the other, and the filters at the end.
#[derive(Clone, Debug, Default)]
pub(super) struct Group {
    /// Whether an empty pattern stays at its begin. Its solution has the values from outside.
    /// A pattern that is joined with the empty one takes its place (SPARQL 1.2, 18.3.2.9).
    pub is_empty_first: bool,
    pub steps: Vec<Step>,
    pub filters: Vec<Calculation>,
    /// Every variable that solutions can have.
    pub provided: Slots,
    /// Every variable that stands somewhere in it, also in an `EXISTS`.
    pub mentioned: Slots,
}

#[derive(Clone, Debug)]
pub(super) enum Step {
    Links(Vec<Link>),
    Join(Pattern),
    /// `OPTIONAL`, with the filters of its group. They can read the solutions before it.
    Optional(Arc<Group>, Vec<Calculation>),
    Minus(Arc<Group>),
    Bind(Calculation, Slot),
}
#[derive(Clone, Debug)]
pub(super) enum Pattern {
    Group(Arc<Group>),
    Union(Vec<Arc<Group>>),
    Table(Table),
    Select(Arc<Select>),
    /// A group over the statements of the input alone.
    OfInput(Arc<Group>),
}

/// A part of a basic graph pattern.
#[derive(Clone, Debug)]
pub(super) enum Link {
    Triple([Node; 3]),
    /// Each has the solutions of its own links, so equal ones stay.
    Alternatives(Vec<Vec<Self>>),
    /// A path that gives each pair of nodes once.
    Walk {
        from: Node,
        path: Path,
        to: Node,
    },
    /// A triple term and what it consists of.
    Quoted(Slot, [Node; 3]),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Node {
    Slot(Slot),
    Constant(Constant),
}
impl Node {
    pub const fn slot(self) -> Option<Slot> {
        match self {
            Self::Slot(slot) => Some(slot),
            Self::Constant(_) => None,
        }
    }
}
impl Link {
    pub fn visit(&self, look: &mut impl FnMut(Slot)) {
        match self {
            Self::Triple(nodes) => nodes.iter().filter_map(|node| node.slot()).for_each(look),
            Self::Walk { from, to, .. } => {
                [from, to]
                    .iter()
                    .filter_map(|node| node.slot())
                    .for_each(look);
            }
            Self::Quoted(term, nodes) => {
                look(*term);
                nodes.iter().filter_map(|node| node.slot()).for_each(look);
            }
            Self::Alternatives(parts) => {
                for link in parts.iter().flatten() {
                    link.visit(&mut *look);
                }
            }
        }
    }
    pub fn slots<'l>(links: impl IntoIterator<Item = &'l Self>) -> Slots {
        let mut slots = Slots::new();
        for link in links {
            link.visit(&mut |slot| {
                slots.insert(slot);
            });
        }
        slots
    }
}

/// Solutions that the query writes out.
#[derive(Clone, Debug)]
pub(super) struct Table {
    pub columns: Vec<Slot>,
    pub rows: Vec<Vec<Option<Constant>>>,
}

/// An expression, with the patterns that it asks about.
#[derive(Clone, Debug)]
pub(super) struct Calculation {
    pub expression: Expression<Operand>,
    pub exists: Vec<Exists>,
    /// If the expression makes new terms.
    pub naming: Option<Naming>,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Operand {
    Constant(Term),
    Variable(Slot),
    /// Whether the variable has a value.
    Bound(Slot),
}
/// Whether a pattern has a solution that fits a row. The answer has a column of its own, with
/// a value for yes.
#[derive(Clone, Debug)]
pub(super) struct Exists {
    pub answer: Slot,
    pub group: Arc<Group>,
}
impl Calculation {
    /// The variables whose values the expression reads.
    pub fn read(&self) -> Slots {
        let mut slots = Slots::new();
        self.expression.visit(&mut |operand| match operand {
            Operand::Variable(slot) | Operand::Bound(slot) => {
                slots.insert(*slot);
            }
            Operand::Constant(_) => {}
        });
        slots
    }
    /// How many columns a row needs for it, beside those that it reads.
    pub fn added(&self) -> usize {
        self.exists.len() + self.naming.iter().map(Naming::added).sum::<usize>()
    }
    /// Those that stand somewhere in it.
    pub fn mentioned(&self) -> Slots {
        let mut slots = self.read();
        for exists in &self.exists {
            slots.extend(&exists.group.mentioned);
        }
        slots
    }
}
