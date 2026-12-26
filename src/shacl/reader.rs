use super::{
    Entailment, IllFormed, Shape, ShapeError, ShapeIndex, ShapeProblem, Shapes, ShapesGraph,
    discovery::Kinds, error::Role, recursion::Recursion, values::Values, vocabulary as v,
};
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::{Severity, ShaclPath};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Reads the shapes of one graph.
pub(super) struct Reader<'g> {
    graph: &'g ShapesGraph,
    kinds: Kinds<'g>,
    /// The shapes that are not deactivated, and their places.
    // bounded: by the statements of the shapes graph, as is the map.
    active: Vec<&'g Term>,
    places: HashMap<&'g Term, ShapeIndex>,
    entailments: Vec<Entailment>,
    /// The shapes that have each property shape.
    parents: HashMap<&'g Term, Vec<&'g Term>>,
}
impl<'g> Reader<'g> {
    /// For all shapes of the graph.
    pub fn new(graph: &'g ShapesGraph) -> Result<Self, ShapeError> {
        Self::of(graph, |kinds| kinds.shapes(graph))
    }
    /// For these shapes, and those that they refer to.
    pub fn from(
        graph: &'g ShapesGraph,
        shapes: impl IntoIterator<Item = &'g Term>,
    ) -> Result<Self, ShapeError> {
        // bounded: by the statements of the shapes graph.
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        found.extend(shapes.into_iter().filter(|shape| seen.insert(*shape)));
        let mut place = 0;
        while let Some(shape) = found.get(place).copied() {
            place += 1;
            let nested = graph.referred_by(shape).into_iter();
            found.extend(nested.filter(|shape| seen.insert(*shape)));
        }
        Self::of(graph, |_| found)
    }
    fn of(
        graph: &'g ShapesGraph,
        shapes: impl FnOnce(&Kinds<'g>) -> Vec<&'g Term>,
    ) -> Result<Self, ShapeError> {
        let mut reader = Self {
            graph,
            kinds: Kinds::new(graph),
            active: Vec::new(),
            places: HashMap::new(),
            entailments: Vec::new(),
            parents: HashMap::new(),
        };
        reader.read_statements_about_the_graph()?;
        for parent in graph.subjects() {
            for property in graph.objects(parent, v::PROPERTY) {
                reader.parents.entry(property).or_default().push(parent);
            }
        }
        for id in shapes(&reader.kinds) {
            let values = reader.values(id);
            if !matches!(id, Term::Iri(_) | Term::BlankNode(_)) {
                return Err(values.ill_formed(v::PROPERTY, IllFormed::NoShape));
            }
            if !values.deactivated()? {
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
            role: Role::Shape,
        }
    }
    /// What changes the meaning of shapes from outside of them.
    fn read_statements_about_the_graph(&mut self) -> Result<(), ShapeError> {
        let mut entailments = BTreeSet::new();
        for id in self.graph.subjects() {
            let values = self.values(id);
            if self.kinds.components.has(id) {
                return Err(values.error(v::COMPONENT, ShapeProblem::Unsupported));
            }
            entailments.extend(values.entailments(&self.kinds)?);
            // A severity, a message or a deactivation of one constraint.
            if values.all(v::REIFIES).next().is_some() {
                for property in [v::SEVERITY, v::MESSAGE, v::DEACTIVATED] {
                    if values.all(property).next().is_some() {
                        return Err(values.error(v::REIFIES, ShapeProblem::Unsupported));
                    }
                }
            }
        }
        self.entailments = entailments.into_iter().collect();
        Ok(())
    }
    pub const fn graph(&self) -> &'g ShapesGraph {
        self.graph
    }
    /// The shapes that have a property shape.
    pub fn parents(&self, property_shape: &Term) -> &[&'g Term] {
        self.parents.get(property_shape).map_or(&[], Vec::as_slice)
    }
    /// The place of a shape. `None` if it is deactivated.
    pub fn place(&self, id: &Term) -> Option<ShapeIndex> {
        self.places.get(id).copied()
    }
    pub fn read(&self) -> Result<Shapes, ShapeError> {
        let shapes = self.active.iter().map(|id| self.shape(id));
        let shapes = shapes.collect::<Result<Vec<_>, _>>()?;
        if let Some(index) = Recursion::find(&shapes) {
            let values = self.values(self.active[index.0]);
            return Err(values.error(v::PROPERTY, ShapeProblem::Recursive));
        }
        Ok(Shapes {
            shapes,
            hierarchy: self.graph.hierarchy(),
            entailments: self.entailments.clone(),
        })
    }
    fn shape(&self, id: &'g Term) -> Result<Shape, ShapeError> {
        let values = self.values(id);
        Self::refuse_other_terms(values)?;
        let mut constraints = values.constraints()?;
        constraints.extend(values.relations()?);
        constraints.extend(values.shape_constraints()?);
        let nested = constraints.iter();
        let nested = nested.map(|constraint| self.nested(values, constraint));
        Ok(Shape {
            nested: nested.collect(),
            id: id.clone(),
            path: self.path(values)?,
            targets: self.kinds.targets(values)?,
            constraints,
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
                return Err(values.ill_formed(v::PATH, IllFormed::Missing));
            }
            return Ok(None);
        };
        if self.kinds.node_shapes.has(values.id) {
            return Err(values.ill_formed(v::PATH, IllFormed::PathOfNodeShape));
        }
        values.property_path(v::PATH, path).map(Some)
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
