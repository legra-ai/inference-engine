use super::{
    IllFormed, Shape, ShapeError, ShapeIndex, ShapeProblem, ShapeTarget, Shapes, ShapesGraph,
    discovery::Kinds, recursion::Recursion, values::Values, vocabulary as v,
};
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::{Severity, ShaclPath};
use std::collections::HashMap;

const TARGET_NODE: &str = "http://www.w3.org/ns/shacl#targetNode";
const TARGET_CLASS: &str = "http://www.w3.org/ns/shacl#targetClass";
const TARGET_SUBJECTS: &str = "http://www.w3.org/ns/shacl#targetSubjectsOf";
const TARGET_OBJECTS: &str = "http://www.w3.org/ns/shacl#targetObjectsOf";

/// Reads the shapes of one graph.
pub(super) struct Reader<'g> {
    graph: &'g ShapesGraph,
    kinds: Kinds<'g>,
    /// The shapes that are not deactivated, and their places.
    // bounded: by the statements of the shapes graph, as is the map.
    active: Vec<&'g Term>,
    places: HashMap<&'g Term, ShapeIndex>,
}
impl<'g> Reader<'g> {
    pub fn new(graph: &'g ShapesGraph) -> Result<Self, ShapeError> {
        let mut reader = Self {
            graph,
            kinds: Kinds::new(graph),
            active: Vec::new(),
            places: HashMap::new(),
        };
        reader.refuse_statements_about_the_graph()?;
        for id in reader.kinds.shapes(graph) {
            let values = reader.values(id);
            if !matches!(id, Term::Iri(_) | Term::BlankNode(_)) {
                return Err(values.ill_formed(v::PROPERTY, IllFormed::NoShape));
            }
            if !Self::deactivated(values)? {
                let place = ShapeIndex(reader.active.len());
                reader.places.insert(id, place);
                reader.active.push(id);
            }
        }
        Ok(reader)
    }
    const fn values(&self, id: &'g Term) -> Values<'g> {
        Values {
            graph: self.graph,
            id,
        }
    }
    /// What changes the meaning of shapes from outside of them.
    fn refuse_statements_about_the_graph(&self) -> Result<(), ShapeError> {
        for id in self.graph.subjects() {
            let values = self.values(id);
            if self.kinds.components.has(id) {
                return Err(values.error(v::COMPONENT, ShapeProblem::Unsupported));
            }
            if values.all(v::ENTAILMENT).next().is_some() {
                return Err(values.error(v::ENTAILMENT, ShapeProblem::Unsupported));
            }
            // A severity, a message or a deactivation of one constraint.
            if values.all(v::REIFIES).next().is_some() {
                for property in [v::SEVERITY, v::MESSAGE, v::DEACTIVATED] {
                    if values.all(property).next().is_some() {
                        return Err(values.error(v::REIFIES, ShapeProblem::Unsupported));
                    }
                }
            }
        }
        Ok(())
    }
    fn deactivated(values: Values<'_>) -> Result<bool, ShapeError> {
        match values.one(v::DEACTIVATED)? {
            None => Ok(false),
            Some(value @ Term::Literal(_)) => values.boolean(v::DEACTIVATED, value),
            // A node expression.
            Some(_) => Err(values.error(v::DEACTIVATED, ShapeProblem::Unsupported)),
        }
    }
    pub fn read(self) -> Result<Shapes, ShapeError> {
        let shapes = self.active.iter().map(|id| self.shape(id));
        let shapes = shapes.collect::<Result<Vec<_>, _>>()?;
        if let Some(index) = Recursion::find(&shapes) {
            let values = self.values(self.active[index.0]);
            return Err(values.error(v::PROPERTY, ShapeProblem::Recursive));
        }
        Ok(Shapes {
            shapes,
            hierarchy: self.graph.hierarchy(),
        })
    }
    fn shape(&self, id: &'g Term) -> Result<Shape, ShapeError> {
        let values = self.values(id);
        Self::refuse_other_terms(values)?;
        Ok(Shape {
            id: id.clone(),
            path: self.path(values)?,
            targets: self.targets(values)?,
            constraints: values.constraints()?,
            properties: self.properties(values)?,
            severity: Self::severity(values)?,
            messages: Self::messages(values)?,
        })
    }
    fn refuse_other_terms(values: Values<'_>) -> Result<(), ShapeError> {
        for (property, _) in values.graph.about(values.id) {
            let Some(name) = v::local(property.as_str()) else {
                continue;
            };
            if v::UNSUPPORTED.contains(&name) {
                return Err(values.error(property.as_str(), ShapeProblem::Unsupported));
            }
            if !v::SUPPORTED.contains(&name) && !v::DESCRIPTIVE.contains(&name) {
                return Err(values.ill_formed(property.as_str(), IllFormed::UnknownTerm));
            }
        }
        Ok(())
    }
    fn path(&self, values: Values<'_>) -> Result<Option<ShaclPath>, ShapeError> {
        let Some(path) = values.one(v::PATH)? else {
            if self.kinds.property_shapes.has(values.id) {
                return Err(values.ill_formed(v::PATH, IllFormed::NoPath));
            }
            return Ok(None);
        };
        if self.kinds.node_shapes.has(values.id) {
            return Err(values.ill_formed(v::PATH, IllFormed::PathOfNodeShape));
        }
        match path {
            Term::Iri(iri) => Ok(Some(ShaclPath::Predicate(iri.clone()))),
            Term::BlankNode(_) => Err(values.error(v::PATH, ShapeProblem::Unsupported)),
            _ => Err(values.ill_formed(v::PATH, IllFormed::NoNode)),
        }
    }
    fn targets(&self, values: Values<'_>) -> Result<Vec<ShapeTarget>, ShapeError> {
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
        let typed =
            self.kinds.node_shapes.has(values.id) || self.kinds.property_shapes.has(values.id);
        if typed && self.kinds.classes.has(values.id) {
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
    fn properties(&self, values: Values<'_>) -> Result<Vec<ShapeIndex>, ShapeError> {
        // bounded: by the statements of the shape.
        let mut properties = Vec::new();
        for value in values.all(v::PROPERTY) {
            if self.graph.objects(value, v::PATH).next().is_none() {
                let reason = match value {
                    Term::Iri(_) | Term::BlankNode(_) => IllFormed::OnlyForProperties,
                    _ => IllFormed::NoShape,
                };
                return Err(values.ill_formed(v::PROPERTY, reason));
            }
            // A shape without a place is deactivated.
            properties.extend(self.places.get(value));
        }
        Ok(properties)
    }
    fn severity(values: Values<'_>) -> Result<Severity, ShapeError> {
        let Some(severity) = values.one(v::SEVERITY)? else {
            return Ok(Severity::default());
        };
        let iri = values.iri(v::SEVERITY, severity)?;
        Severity::from_iri(iri.as_str())
            .map_err(|_| values.ill_formed(v::SEVERITY, IllFormed::NoIri))
    }
    fn messages(values: Values<'_>) -> Result<Vec<Literal>, ShapeError> {
        let messages = values.all(v::MESSAGE).map(|message| {
            let error = || values.ill_formed(v::MESSAGE, IllFormed::NotA("text"));
            let Term::Literal(text) = message else {
                return Err(error());
            };
            let known = v::TEXTS.contains(&text.metadata().datatype().as_str());
            known.then(|| text.clone()).ok_or_else(error)
        });
        messages.collect()
    }
}
