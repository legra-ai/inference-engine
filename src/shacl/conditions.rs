//! What the target nodes of rules have to conform to.
use super::{
    IllFormed, Shape, ShapeError, ShapeIndex, ShapeProblem, Shapes, ShapesGraph, discovery::Kinds,
    reader::Reader, values::Values, vocabulary as v,
};
use rdf_structural_model::Term;
use shacl_structural_model::Severity;
use std::collections::HashMap;

/// The conditions of the rules that run.
///
/// A shape with the targets of a rule stands for its condition, and refers to the shapes that
/// the rule names. A node conforms if that shape has no result for it.
#[derive(Clone, Debug)]
pub(crate) struct Conditions {
    pub shapes: Shapes,
    /// Each shape that stands for a condition, and the number of this.
    // bounded: by the statements of the shapes graph.
    pub roots: Vec<(ShapeIndex, usize)>,
}
/// Puts them together, rule by rule.
pub(super) struct ConditionsReader<'g> {
    graph: &'g ShapesGraph,
    kinds: &'g Kinds<'g>,
    reader: Reader<'g>,
    shapes: Shapes,
    /// The number of each set of shapes.
    // bounded: by the statements of the shapes graph, as is the other one.
    numbers: HashMap<Vec<ShapeIndex>, usize>,
    roots: Vec<(ShapeIndex, usize)>,
}
impl<'g> ConditionsReader<'g> {
    /// Read the shapes that some rules name. All of them have to be well-formed.
    pub fn new(
        graph: &'g ShapesGraph,
        kinds: &'g Kinds<'g>,
        rules: impl Iterator<Item = Values<'g>>,
    ) -> Result<Self, ShapeError> {
        // bounded: by the statements of the shapes graph.
        let mut wanted = Vec::new();
        for rule in rules {
            for shape in rule.all(v::CONDITION) {
                if !matches!(shape, Term::Iri(_) | Term::BlankNode(_)) {
                    return Err(rule.ill_formed(v::CONDITION, IllFormed::NoShape));
                }
                if graph.about(shape).is_empty() {
                    // Every node conforms to a shape without constraints. It is more likely that
                    // the shapes graph lacks them.
                    return Err(rule.error(v::CONDITION, ShapeProblem::NothingKnown));
                }
                wanted.extend(Self::with_superclasses(graph, kinds, shape));
            }
        }
        let reader = Reader::from(graph, wanted)?;
        let mut shapes = reader.read()?;
        for shape in &mut shapes.shapes {
            // Here they are only for the nodes of the rules.
            shape.targets.clear();
        }
        Ok(Self {
            graph,
            kinds,
            reader,
            shapes,
            numbers: HashMap::new(),
            roots: Vec::new(),
        })
    }
    /// A shape that is a class stands for those above it, too.
    fn with_superclasses(
        graph: &'g ShapesGraph,
        kinds: &Kinds<'g>,
        shape: &'g Term,
    ) -> Vec<&'g Term> {
        let is_both = |shape: &Term| kinds.node_shapes.has(shape) && kinds.classes.has(shape);
        if !is_both(shape) {
            return vec![shape];
        }
        let mut all = kinds.above(graph, shape);
        all.retain(|shape| is_both(shape));
        all
    }
    /// The number of the condition of a rule that belongs to these shapes. `None` if every node
    /// conforms.
    pub fn number(
        &mut self,
        rule: Values<'g>,
        owners: &[Values<'g>],
    ) -> Result<Option<usize>, ShapeError> {
        let shapes = rule.all(v::CONDITION);
        let shapes = shapes.flat_map(|id| Self::with_superclasses(self.graph, self.kinds, id));
        // Every node conforms to a deactivated shape.
        let mut shapes: Vec<_> = shapes.filter_map(|id| self.reader.place(id)).collect();
        shapes.sort_unstable();
        shapes.dedup();
        if shapes.is_empty() || owners.is_empty() {
            return Ok(None);
        }
        let next = self.numbers.len();
        let number = *self.numbers.entry(shapes.clone()).or_insert(next);
        for owner in owners {
            self.roots.push((ShapeIndex(self.shapes.len()), number));
            self.shapes.shapes.push(Shape {
                id: owner.id.clone(),
                path: None,
                targets: self.kinds.targets(*owner)?,
                constraints: Vec::new(),
                nested: Vec::new(),
                annotations: Vec::new(),
                properties: shapes.clone(),
                severity: Severity::default(),
                messages: Vec::new(),
            });
        }
        Ok(Some(number))
    }
    /// `None` if no rule has one.
    pub fn finish(self) -> Option<Conditions> {
        let Self { shapes, roots, .. } = self;
        (!roots.is_empty()).then_some(Conditions { shapes, roots })
    }
}
