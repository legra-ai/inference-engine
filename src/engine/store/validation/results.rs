//! The results of a validation, read back from scratch storage.
use super::output::ResultRow;
use crate::{
    engine::{
        finding::FirstFindings,
        id::{GraphId, Id},
        store::{EncodedTerm, Env, Handle, texts::TextReader},
    },
    shacl::{Constraint, Shape, Shapes},
};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;
use shacl_structural_model::{Component, Severity, ShaclPath};
use sort_governor::{ColumnCursor, ColumnRun};
use std::{borrow::Cow, collections::VecDeque, io, sync::Arc};

/// A constraint that does not hold for a node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Violated {
    shape: usize,
    constraint: usize,
    pub graph: GraphId,
    pub focus: Id,
    /// A property that is not that of the shape.
    property: Option<Id>,
    /// `None` if the constraint is about all values together.
    pub value: Option<Id>,
    times: u64,
}
impl Violated {
    fn new([shape, constraint, graph, focus, property, value, times]: ResultRow) -> Self {
        // No term has the number 0.
        let term = |number| (number != 0).then(|| Id::from_number(number));
        Self {
            shape: shape as usize,
            constraint: constraint as usize,
            graph: term(graph).map_or(GraphId::DEFAULT, GraphId::named),
            focus: Id::from_number(focus),
            property: term(property),
            value: term(value),
            times,
        }
    }
    fn terms(&self) -> impl Iterator<Item = Id> {
        [
            Some(self.focus),
            self.property,
            self.value,
            self.graph.name(),
        ]
        .into_iter()
        .flatten()
    }
}
/// The results for all graphs, by shape, constraint, graph and focus node.
pub(crate) struct ShapeResults {
    storage: Handle,
    shapes: Arc<Shapes>,
    run: ColumnRun<ResultRow, 7, Env>,
}
impl ShapeResults {
    pub(super) const fn new(
        storage: Handle,
        shapes: Arc<Shapes>,
        run: ColumnRun<ResultRow, 7, Env>,
    ) -> Self {
        Self {
            storage,
            shapes,
            run,
        }
    }
    /// How many different ones there are.
    #[cfg(test)]
    pub fn len(&self) -> u64 {
        self.run.rows()
    }
    pub fn read(&self) -> ShapeResultReader {
        self.reader(self.run.cursor())
    }
    fn reader(&self, rows: ColumnCursor<ResultRow, 7, Env>) -> ShapeResultReader {
        ShapeResultReader {
            shapes: self.shapes.clone(),
            rows,
            waiting: VecDeque::new(),
            texts: TextReader::new(self.storage.0.lexicon.texts()),
        }
    }
    /// Count the results, and pick the first ones, violations before others.
    pub async fn overview(&self) -> io::Result<(SeverityCounts, Vec<ShapeResult>)> {
        let shapes: Vec<_> = self.shapes.iter().collect();
        let mut counts = SeverityCounts::default();
        // bounded: `FirstFindings::COUNT` each.
        let mut first = [Vec::new(), Vec::new()];
        let mut rows = self.run.cursor();
        while let Some(rows) = rows.next().await? {
            for row in rows {
                let violated = Violated::new(*row);
                let severity = shapes[violated.shape].severity_of(violated.constraint);
                counts.add(severity);
                let list = &mut first[usize::from(*severity != Severity::Violation)];
                if list.len() < FirstFindings::COUNT {
                    list.push(violated);
                }
            }
        }
        let mut first = first.concat();
        first.truncate(FirstFindings::COUNT);
        let mut reader = self.reader(self.run.range([u64::MAX; 7]..));
        let mut results = Vec::with_capacity(first.len());
        reader.expect(first).await?;
        while let Some(result) = reader.next().await? {
            results.push(result);
        }
        Ok((counts, results))
    }
}
/// How many different results there are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct SeverityCounts {
    pub violations: u64,
    pub warnings: u64,
    /// Those that do not matter for the conformance.
    pub others: u64,
}
impl SeverityCounts {
    const fn add(&mut self, severity: &Severity) {
        match severity {
            Severity::Violation => self.violations += 1,
            Severity::Warning => self.warnings += 1,
            _ => self.others += 1,
        }
    }
    pub const fn total(&self) -> u64 {
        self.violations + self.warnings + self.others
    }
    /// Whether nothing is wrong.
    pub const fn conforms(&self) -> bool {
        self.violations == 0 && self.warnings == 0
    }
}
/// A result with its terms in N-Triples syntax.
#[derive(Clone, Debug)]
pub(crate) struct ShapeResult {
    shapes: Arc<Shapes>,
    violated: Violated,
    pub graph: Option<String>,
    pub focus: String,
    property: Option<Iri<String>>,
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
    /// The path of the shape, or the property of a value that must not have it. `None` for
    /// other results of a node shape.
    pub fn path(&self) -> Option<Cow<'_, ShaclPath>> {
        let property = self.property.clone().map(ShaclPath::Predicate);
        let property = property.map(Cow::Owned);
        property.or_else(|| self.shape().path().map(Cow::Borrowed))
    }
    /// The node of the shapes graph, in N-Triples syntax.
    pub fn source(&self) -> io::Result<String> {
        EncodedTerm::text_of(self.shape().id())
    }
    pub fn severity(&self) -> &Severity {
        self.shape().severity_of(self.violated.constraint)
    }
    /// The messages of the constraint or the shape, or one that says why the constraint does not hold.
    // bounded: by the shape.
    pub fn messages(&self) -> Vec<Literal> {
        match self.shape().messages_of(self.violated.constraint) {
            [] => vec![Literal::string(self.reason())],
            messages => messages.to_vec(),
        }
    }
    /// The IRI of the kind of constraint.
    pub fn component(&self) -> &'static str {
        macro_rules! component {
            ($name:literal) => {
                concat!("http://www.w3.org/ns/shacl#", $name, "ConstraintComponent")
            };
        }
        match self.constraint() {
            Component::Class(_) => component!("Class"),
            Component::Datatype(_) => component!("Datatype"),
            Component::NodeKind(_) => component!("NodeKind"),
            Component::MinCount(_) => component!("MinCount"),
            Component::MaxCount(_) => component!("MaxCount"),
            Component::MinExclusive(_) => component!("MinExclusive"),
            Component::MinInclusive(_) => component!("MinInclusive"),
            Component::MaxExclusive(_) => component!("MaxExclusive"),
            Component::MaxInclusive(_) => component!("MaxInclusive"),
            Component::MinLength(_) => component!("MinLength"),
            Component::MaxLength(_) => component!("MaxLength"),
            Component::Pattern { .. } => component!("Pattern"),
            Component::HasValue(_) => component!("HasValue"),
            Component::In(_) => component!("In"),
            Component::LanguageIn(_) => component!("LanguageIn"),
            Component::UniqueLang(_) => component!("UniqueLang"),
            Component::Equals(_) => component!("Equals"),
            Component::Disjoint(_) => component!("Disjoint"),
            Component::LessThan(_) => component!("LessThan"),
            Component::LessThanOrEquals(_) => component!("LessThanOrEquals"),
            Component::Not(_) => component!("Not"),
            Component::And(_) => component!("And"),
            Component::Or(_) => component!("Or"),
            Component::Xone(_) => component!("Xone"),
            Component::Node(_) => component!("Node"),
            Component::QualifiedValueShape {
                max_count: None, ..
            } => component!("QualifiedMinCount"),
            Component::QualifiedValueShape { .. } => component!("QualifiedMaxCount"),
            Component::Closed { .. } => component!("Closed"),
            Component::SingleLine(_) => component!("SingleLine"),
            Component::SubsetOf(_) => component!("SubsetOf"),
            Component::SomeValue(_) => component!("SomeValue"),
            Component::MinListLength(_) => component!("MinListLength"),
            Component::MaxListLength(_) => component!("MaxListLength"),
            Component::UniqueMembers(_) => component!("UniqueMembers"),
            Component::MemberShape(_) => component!("MemberShape"),
            Component::RootClass(_) => component!("RootClass"),
            Component::UniqueValuesFor(_) => component!("UniqueValuesFor"),
            Component::ReifierShape { .. } => component!("ReifierShape"),
            other => unreachable!("the reader refuses {other:?}"),
        }
    }
}
/// Reads results one by one. The texts of those that follow are fetched together.
pub(crate) struct ShapeResultReader {
    shapes: Arc<Shapes>,
    rows: ColumnCursor<ResultRow, 7, Env>,
    // bounded: one block of rows.
    waiting: VecDeque<Violated>,
    texts: TextReader,
}
impl ShapeResultReader {
    async fn expect(&mut self, violated: Vec<Violated>) -> io::Result<()> {
        self.waiting = violated.into();
        let terms = self.waiting.iter().flat_map(Violated::terms);
        self.texts.fetch(terms).await
    }
    pub async fn next(&mut self) -> io::Result<Option<ShapeResult>> {
        if self.waiting.is_empty() {
            let Some(rows) = self.rows.next().await? else {
                return Ok(None);
            };
            // bounded: one block of rows.
            let violated = rows.iter().map(|row| Violated::new(*row)).collect();
            self.expect(violated).await?;
        }
        let Some(violated) = self.waiting.pop_front() else {
            return Ok(None);
        };
        let focus = self.texts.get(violated.focus).await?.to_owned();
        let mut other = [None, None, None];
        for (text, id) in
            other
                .iter_mut()
                .zip([violated.graph.name(), violated.value, violated.property])
        {
            if let Some(id) = id {
                *text = Some(self.texts.get(id).await?.to_owned());
            }
        }
        let [graph, value, property] = other;
        let property = property.map(|property| {
            let iri = property.trim_start_matches('<').trim_end_matches('>');
            let iri = Iri::parse_owned(iri.to_owned());
            iri.map_err(|(error, _)| io::Error::other(error))
        });
        Ok(Some(ShapeResult {
            shapes: self.shapes.clone(),
            violated,
            graph,
            focus,
            property: property.transpose()?,
            value,
        }))
    }
}
