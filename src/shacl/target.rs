//! What a shape is for.
use super::{
    IllFormed, ShapeError, ShapeProblem, ShapeTarget, discovery::Kinds, values::Values,
    vocabulary as v,
};
use rdf_structural_model::Term;

const TARGET_NODE: &str = "http://www.w3.org/ns/shacl#targetNode";
const TARGET_CLASS: &str = "http://www.w3.org/ns/shacl#targetClass";
const TARGET_SUBJECTS: &str = "http://www.w3.org/ns/shacl#targetSubjectsOf";
const TARGET_OBJECTS: &str = "http://www.w3.org/ns/shacl#targetObjectsOf";

impl Kinds<'_> {
    /// What a shape is for.
    pub fn targets(&self, values: Values<'_>) -> Result<Vec<ShapeTarget>, ShapeError> {
        // bounded: by the statements of the shape.
        let mut targets = Vec::new();
        for node in values.all(TARGET_NODE) {
            // Any other node is an expression, which only SHACL 1.2 has.
            if !matches!(node, Term::Iri(_) | Term::Literal(_)) {
                return Err(values.error(TARGET_NODE, ShapeProblem::Unsupported));
            }
            targets.push(ShapeTarget::Node(node.clone()));
        }
        for class in values.all(TARGET_CLASS) {
            targets.push(ShapeTarget::Class(values.iri(TARGET_CLASS, class)?));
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
