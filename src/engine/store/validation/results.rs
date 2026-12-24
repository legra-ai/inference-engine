//! The results of a validation, read back from scratch storage.
use super::output::ResultRow;
use crate::{
    engine::{
        id::{GraphId, Id},
        store::{Env, Handle, texts::TextReader},
    },
    shacl::{Constraint, Shape, Shapes},
};
use shacl_structural_model::Component;
use sort_governor::{ColumnCursor, ColumnRun};
use std::{collections::VecDeque, io, sync::Arc};

/// A constraint that does not hold for a node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Violated {
    shape: usize,
    constraint: usize,
    pub graph: GraphId,
    pub focus: Id,
    /// `None` if the constraint is about all values together.
    pub value: Option<Id>,
    times: u64,
}
impl Violated {
    fn new([shape, constraint, graph, focus, value, times]: ResultRow) -> Self {
        // No term has the number 0.
        let term = |number| (number != 0).then(|| Id::from_number(number));
        Self {
            shape: shape as usize,
            constraint: constraint as usize,
            graph: term(graph).map_or(GraphId::DEFAULT, GraphId::named),
            focus: Id::from_number(focus),
            value: term(value),
            times,
        }
    }
    fn terms(&self) -> impl Iterator<Item = Id> {
        [Some(self.focus), self.value, self.graph.name()]
            .into_iter()
            .flatten()
    }
}
/// The results for all graphs, by shape, constraint, graph and focus node.
pub(crate) struct ShapeResults {
    storage: Handle,
    shapes: Arc<Shapes>,
    run: ColumnRun<ResultRow, 6, Env>,
}
impl ShapeResults {
    pub(super) const fn new(
        storage: Handle,
        shapes: Arc<Shapes>,
        run: ColumnRun<ResultRow, 6, Env>,
    ) -> Self {
        Self {
            storage,
            shapes,
            run,
        }
    }
    /// How many different ones there are.
    pub fn len(&self) -> u64 {
        self.run.rows()
    }
    pub fn read(&self) -> ShapeResultReader {
        ShapeResultReader {
            shapes: self.shapes.clone(),
            rows: self.run.cursor(),
            waiting: VecDeque::new(),
            texts: TextReader::new(self.storage.0.lexicon.texts()),
        }
    }
}
/// A result with its terms in N-Triples syntax.
#[derive(Clone, Debug)]
pub(crate) struct ShapeResult {
    shapes: Arc<Shapes>,
    violated: Violated,
    pub graph: Option<String>,
    pub focus: String,
    pub value: Option<String>,
}
impl ShapeResult {
    pub fn shape(&self) -> &Shape {
        let mut shapes = self.shapes.iter();
        shapes
            .nth(self.violated.shape)
            .expect("a result has a shape")
    }
    pub fn constraint(&self) -> &Constraint {
        &self.shape().constraints()[self.violated.constraint]
    }
    /// How often the same result is found. It is more than once if a nested shape gets the
    /// node from several nodes above, and SHACL counts each.
    pub const fn times(&self) -> u64 {
        self.violated.times
    }
    /// The IRI of the kind of constraint.
    pub fn component(&self) -> String {
        let name = match self.constraint() {
            Component::Class(_) => "Class",
            Component::Datatype(_) => "Datatype",
            Component::NodeKind(_) => "NodeKind",
            Component::MinCount(_) => "MinCount",
            Component::MaxCount(_) => "MaxCount",
            Component::MinExclusive(_) => "MinExclusive",
            Component::MinInclusive(_) => "MinInclusive",
            Component::MaxExclusive(_) => "MaxExclusive",
            Component::MaxInclusive(_) => "MaxInclusive",
            Component::MinLength(_) => "MinLength",
            Component::MaxLength(_) => "MaxLength",
            Component::Pattern { .. } => "Pattern",
            Component::HasValue(_) => "HasValue",
            Component::In(_) => "In",
            other => unreachable!("the reader refuses {other:?}"),
        };
        format!("http://www.w3.org/ns/shacl#{name}ConstraintComponent")
    }
}
/// Reads results one by one. The texts of those that follow are fetched together.
pub(crate) struct ShapeResultReader {
    shapes: Arc<Shapes>,
    rows: ColumnCursor<ResultRow, 6, Env>,
    // bounded: one block of rows.
    waiting: VecDeque<Violated>,
    texts: TextReader,
}
impl ShapeResultReader {
    pub async fn next(&mut self) -> io::Result<Option<ShapeResult>> {
        if self.waiting.is_empty() {
            let Some(rows) = self.rows.next().await? else {
                return Ok(None);
            };
            self.waiting = rows.iter().map(|row| Violated::new(*row)).collect();
            let terms = self.waiting.iter().flat_map(Violated::terms);
            self.texts.fetch(terms).await?;
        }
        let Some(violated) = self.waiting.pop_front() else {
            return Ok(None);
        };
        let focus = self.texts.get(violated.focus).await?.to_owned();
        let mut other = [None, None];
        for (text, id) in other
            .iter_mut()
            .zip([violated.graph.name(), violated.value])
        {
            if let Some(id) = id {
                *text = Some(self.texts.get(id).await?.to_owned());
            }
        }
        let [graph, value] = other;
        Ok(Some(ShapeResult {
            shapes: self.shapes.clone(),
            violated,
            graph,
            focus,
            value,
        }))
    }
}
