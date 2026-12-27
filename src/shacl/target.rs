//! What a shape is for.
use super::{
    IllFormed, ShapeError, ShapeProblem, ShapeTarget, discovery::Kinds, values::Values,
    vocabulary as v,
};
use rdf_structural_model::Term;

const TARGET_SUBJECTS: &str = "http://www.w3.org/ns/shacl#targetSubjectsOf";
const TARGET_OBJECTS: &str = "http://www.w3.org/ns/shacl#targetObjectsOf";

impl<'g> Values<'g> {
    /// The target nodes that have to be calculated.
    pub fn target_expressions(self) -> impl Iterator<Item = &'g Term> {
        let nodes = self.all(v::TARGET_NODE);
        nodes.filter(|node| !matches!(node, Term::Iri(_) | Term::Literal(_)))
    }
    /// Whether an expression is `[]`, which gives nothing.
    #[cfg(feature = "engine")]
    pub fn is_empty_expression(self, node: &Term) -> bool {
        matches!(node, Term::BlankNode(_)) && self.graph.about(node).is_empty()
    }
}
impl Kinds<'_> {
    /// What a shape is for, if nothing of it has to be calculated.
    pub fn targets(&self, values: Values<'_>) -> Result<Vec<ShapeTarget>, ShapeError> {
        if values.target_expressions().next().is_some() {
            return Err(values.error(v::TARGET_NODE, ShapeProblem::Unsupported));
        }
        self.stated_targets(values)
    }
    /// What a shape is for, without what has to be calculated.
    pub fn stated_targets(&self, values: Values<'_>) -> Result<Vec<ShapeTarget>, ShapeError> {
        let nodes = values.all(v::TARGET_NODE);
        let nodes = nodes.filter(|node| matches!(node, Term::Iri(_) | Term::Literal(_)));
        // bounded: by the statements of the shape.
        let mut targets: Vec<_> = nodes.cloned().map(ShapeTarget::Node).collect();
        for class in values.all(v::TARGET_CLASS) {
            targets.push(ShapeTarget::Class(values.iri(v::TARGET_CLASS, class)?));
        }
        for property in values.all(TARGET_SUBJECTS) {
            let property = values.iri(TARGET_SUBJECTS, property)?;
            targets.push(ShapeTarget::SubjectsOf(property));
        }
        for property in values.all(TARGET_OBJECTS) {
            let property = values.iri(TARGET_OBJECTS, property)?;
            targets.push(ShapeTarget::ObjectsOf(property));
        }
        let typed = self.node_shapes.has(values.id) || self.property_shapes.has(values.id);
        if typed && self.classes.has(values.id) {
            let Term::Iri(class) = values.id else {
                return Err(values.ill_formed(v::TYPE, IllFormed::ClassWithoutIri));
            };
            let implicit = ShapeTarget::Class(class.clone());
            if !targets.contains(&implicit) {
                targets.push(implicit);
            }
        }
        Ok(targets)
    }
}
