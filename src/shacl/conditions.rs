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
    kinds: &'g Kinds<'g>,
    reader: Reader<'g>,
    shapes: Shapes,
    /// The number of each set of shapes, and of each with the shapes whose targets alone count.
    // bounded: by the statements of the shapes graph, as is the other one.
    numbers: HashMap<(Vec<ShapeIndex>, Vec<&'g Term>), usize>,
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
                wanted.push(shape);
            }
        }
        let reader = Reader::from(graph, wanted)?;
        let shapes = reader.read()?;
        shapes.check_queries()?;
        Ok(Self {
            kinds,
            reader,
            shapes,
            numbers: HashMap::new(),
            roots: Vec::new(),
        })
    }
    /// The number of the condition of a rule that belongs to these shapes. `None` if every node
    /// conforms.
    pub fn number(
        &mut self,
        rule: Values<'g>,
        owners: &[Values<'g>],
    ) -> Result<Option<usize>, ShapeError> {
        let shapes = rule.all(v::CONDITION);
        let shapes = self.reader.conditions(shapes);
        if shapes.is_empty() || owners.is_empty() {
            return Ok(None);
        }
        self.add((shapes, Vec::new()), owners).map(Some)
    }
    /// The number of a condition for exactly the target nodes of these shapes, whether a rule has
    /// `sh:condition` or not.
    pub fn number_of_targets(
        &mut self,
        rule: Values<'g>,
        owners: &[Values<'g>],
    ) -> Result<usize, ShapeError> {
        let shapes = self.reader.conditions(rule.all(v::CONDITION));
        let named = (shapes, owners.iter().map(|owner| owner.id).collect());
        match self.numbers.get(&named) {
            Some(number) => Ok(*number),
            None => self.add(named, owners),
        }
    }
    fn add(
        &mut self,
        named: (Vec<ShapeIndex>, Vec<&'g Term>),
        owners: &[Values<'g>],
    ) -> Result<usize, ShapeError> {
        let shapes = named.0.clone();
        let next = self.numbers.len();
        let number = *self.numbers.entry(named).or_insert(next);
        for owner in owners {
            self.roots.push((ShapeIndex(self.shapes.len()), number));
            self.shapes.shapes.push(Shape {
                id: owner.id.clone(),
                path: None,
                targets: self.kinds.targets(*owner)?,
                constraints: Vec::new(),
                nested: Vec::new(),
                annotations: Vec::new(),
                conditions: Vec::new(),
                queries: Vec::new(),
                calculated: None,
                properties: shapes.clone(),
                severity: Severity::default(),
                messages: Vec::new(),
            });
        }
        Ok(number)
    }
    /// `None` if no rule needs one.
    pub fn finish(self) -> Option<Conditions> {
        let Self { shapes, roots, .. } = self;
        (!roots.is_empty()).then_some(Conditions { shapes, roots })
    }
}
