use super::{
    Entailment, IllFormed, Shape, ShapeError, ShapeIndex, ShapeProblem, ShapeTarget, Shapes,
    ShapesGraph,
    annotation::Annotations,
    by_types::ByTypes,
    discovery::Kinds,
    error::Role,
    recursion::Recursion,
    values::{Switch, Values},
    vocabulary as v,
};
#[cfg(feature = "engine")]
use super::{
    rules::{CalculatedValues, Switched},
    sparql::{Ignored, QueryReader},
};
#[cfg(feature = "engine")]
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::ShaclPath;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Reads the shapes of one graph.
pub(super) struct Reader<'g> {
    graph: &'g ShapesGraph,
    kinds: Kinds<'g>,
    /// The shapes that are not deactivated, and their places.
    // bounded: by the statements of the shapes graph, as is the map.
    active: Vec<&'g Term>,
    places: HashMap<&'g Term, Option<ShapeIndex>>,
    entailments: Vec<Entailment>,
    /// Whether it reads all shapes since an expression can give any.
    needs_all: bool,
    annotations: Annotations<'g>,
    /// The shapes that have each property shape.
    parents: HashMap<&'g Term, Vec<&'g Term>>,
    /// The values of `sh:sparql`.
    // bounded: by the statements of the shapes graph.
    constraints: HashSet<&'g Term>,
    #[cfg(feature = "engine")]
    queries: QueryReader<'g>,
    /// The properties for which shapes calculate values.
    #[cfg(feature = "engine")]
    derived: HashSet<&'g str>,
}
impl<'g> Reader<'g> {
    /// What only the engine can do.
    const NOT_HERE: &'static [&'static str] = if cfg!(feature = "engine") {
        &[]
    } else {
        &[
            "sparql",
            "expression",
            "nodeByExpression",
            "values",
            "defaultValue",
        ]
    };

    /// For all shapes of the graph.
    pub fn new(graph: &'g ShapesGraph) -> Result<Self, ShapeError> {
        Self::of(graph, |kinds| kinds.shapes(graph))
    }
    /// For the shapes that these conditions stand for, and those that they refer to.
    pub fn from(
        graph: &'g ShapesGraph,
        conditions: impl IntoIterator<Item = &'g Term>,
    ) -> Result<Self, ShapeError> {
        #[cfg_attr(not(feature = "engine"), allow(unused_mut))]
        let mut needs_all = false;
        let reader = Self::of(graph, |kinds| {
            // bounded: by the statements of the shapes graph.
            let mut found = Vec::new();
            let mut seen = HashSet::new();
            let shapes = conditions.into_iter();
            let shapes = shapes.flat_map(|shape| kinds.of_condition(graph, shape));
            found.extend(shapes.filter(|shape| seen.insert(*shape)));
            let mut place = 0;
            while let Some(shape) = found.get(place).copied() {
                place += 1;
                let nested = graph.referred_by(shape).into_iter();
                // Any of them can be a condition.
                let nested = nested.flat_map(|shape| kinds.of_condition(graph, shape));
                found.extend(nested.filter(|shape| seen.insert(*shape)));
                // An expression can give any shape.
                #[cfg(feature = "engine")]
                if graph.objects(shape, v::NODE_BY_EXPRESSION).next().is_some() {
                    needs_all = true;
                    return kinds.shapes(graph);
                }
            }
            found
        });
        match reader {
            Ok(reader) => Ok(Self {
                needs_all,
                ..reader
            }),
            Err(error) => Err(Self::explained(error, needs_all)),
        }
    }
    #[cfg_attr(not(feature = "engine"), allow(unused_variables))]
    fn explained(error: ShapeError, needs_all: bool) -> ShapeError {
        #[cfg(feature = "engine")]
        if needs_all {
            return error.can_be_needed();
        }
        error
    }
    /// The shapes, if all of them can be used.
    pub fn read_all(&self) -> Result<Shapes, ShapeError> {
        let read = || {
            let shapes = self.read()?;
            #[cfg(feature = "engine")]
            shapes.check_queries()?;
            Ok(shapes)
        };
        read().map_err(|error| Self::explained(error, self.needs_all))
    }
    fn of(
        graph: &'g ShapesGraph,
        shapes: impl FnOnce(&Kinds<'g>) -> Vec<&'g Term>,
    ) -> Result<Self, ShapeError> {
        let kinds = Kinds::new(graph);
        let mut reader = Self {
            graph,
            #[cfg(feature = "engine")]
            queries: QueryReader::new(graph, &kinds),
            #[cfg(feature = "engine")]
            derived: CalculatedValues::properties(graph),
            kinds,
            constraints: HashSet::new(),
            active: Vec::new(),
            places: HashMap::new(),
            entailments: Vec::new(),
            annotations: Annotations::new(graph),
            needs_all: false,
            parents: HashMap::new(),
        };
        reader.read_statements_about_the_graph()?;
        for parent in graph.subjects() {
            for property in graph.objects(parent, v::PROPERTY) {
                reader.parents.entry(property).or_default().push(parent);
            }
            reader.constraints.extend(graph.objects(parent, v::SPARQL));
        }
        for id in shapes(&reader.kinds) {
            let values = reader.values(id);
            if !matches!(id, Term::Iri(_) | Term::BlankNode(_)) {
                return Err(values.ill_formed(v::PROPERTY, IllFormed::NoShape));
            }
            let is_off = matches!(values.switch()?, Switch::Off);
            let place = (!is_off).then(|| {
                reader.active.push(id);
                ShapeIndex(reader.active.len() - 1)
            });
            reader.places.insert(id, place);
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
            #[cfg(not(feature = "engine"))]
            if self.kinds.components.has(id) {
                return Err(values.error(v::COMPONENT, ShapeProblem::Unsupported));
            }
            entailments.extend(values.entailments(&self.kinds)?);
            if self.annotations.without_meaning(values) {
                return Err(values.error(v::DEACTIVATED, ShapeProblem::Unsupported));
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
        let place = self.places.get(id);
        debug_assert!(place.is_some(), "{id:?} was not found as a shape");
        place.copied().flatten()
    }
    /// The places of the shapes that some conditions stand for, without the deactivated ones.
    pub fn conditions(&self, shapes: impl Iterator<Item = &'g Term>) -> Vec<ShapeIndex> {
        let shapes = shapes.flat_map(|shape| self.kinds.of_condition(self.graph, shape));
        // bounded: by the statements of the shapes graph.
        let mut places: Vec<_> = shapes.filter_map(|shape| self.place(shape)).collect();
        places.sort_unstable();
        places.dedup();
        places
    }
    pub fn read(&self) -> Result<Shapes, ShapeError> {
        // bounded: by the statements of the shapes graph.
        let mut shapes = Vec::with_capacity(self.active.len());
        #[cfg(feature = "engine")]
        let mut ignored = Vec::new();
        for id in &self.active {
            #[cfg_attr(not(feature = "engine"), allow(unused_mut))]
            let mut shape = self.shape(id)?;
            #[cfg(feature = "engine")]
            {
                let values = self.values(id);
                let path = shape.path.as_ref();
                let queries = self.queries.of_shape(values, path, &self.annotations)?;
                shape.queries = queries.constraints;
                let expressions =
                    self.queries
                        .expressions(values, &self.annotations, &self.derived)?;
                shape.queries.extend(expressions);
                ignored.extend(queries.ignored);
                ignored.extend(Ignored::empty_targets(values));
                let switches = self.switches(values, &shape)?;
                ignored.extend(Ignored::unknown_variables(values, &shape, &switches));
                shape.calculated =
                    CalculatedValues::read(values, &switches, &self.derived, &self.queries)?;
            }
            shapes.push(shape);
        }
        if let Some((index, problem)) = Recursion::find(&shapes) {
            let values = self.values(self.active[index.0]);
            let property = match problem {
                ShapeProblem::TooLarge => v::CONDITION,
                _ => v::PROPERTY,
            };
            return Err(values.error(property, problem));
        }
        Ok(Shapes {
            shapes,
            hierarchy: self.graph.hierarchy(),
            by_types: ByTypes::new(self.graph, &self.kinds),
            entailments: self.entailments.clone(),
            #[cfg(feature = "engine")]
            ignored,
            #[cfg(feature = "engine")]
            deactivated: self.deactivated(),
        })
    }
    #[cfg(feature = "engine")]
    fn deactivated(&self) -> Vec<Iri<String>> {
        let places = self.places.iter();
        let places = places.filter_map(|(id, place)| match (id, place) {
            (Term::Iri(iri), None) => Some(iri.clone()),
            _ => None,
        });
        // bounded: by the statements of the shapes graph.
        let mut names: Vec<_> = places.collect();
        names.sort_unstable_by(|one, other| one.as_str().cmp(other.as_str()));
        names
    }
    fn shape(&self, id: &'g Term) -> Result<Shape, ShapeError> {
        let values = self.values(id);
        self.refuse_other_terms(values)?;
        let mut declared = values.constraints()?;
        declared.extend(values.relations()?);
        declared.extend(values.shape_constraints()?);
        // bounded: by the statements of the shape, as is the other one.
        let (mut constraints, mut annotations) = (Vec::new(), Vec::new());
        for declared in declared {
            if let Some(annotation) = self.annotations.about(values, &declared)? {
                constraints.push(declared.constraint);
                annotations.push(annotation);
            }
        }
        let mut targets = if cfg!(feature = "engine") {
            self.kinds.stated_targets(values)?
        } else {
            self.kinds.targets(values)?
        };
        let matching = values.all(v::TARGET_WHERE);
        targets.extend(matching.map(|shape| ShapeTarget::Where(self.place(shape))));
        let severity = values.one(v::SEVERITY)?;
        let severity = severity.map(|severity| values.severity(severity));
        let nested = constraints.iter();
        let nested = nested.map(|constraint| self.nested(values, constraint));
        Ok(Shape {
            nested: nested.collect(),
            id: id.clone(),
            path: self.path(values)?,
            targets,
            conditions: self.conditions(values.all(v::CONDITION)),
            constraints,
            properties: self
                .properties(values)?
                .iter()
                .map(|(place, _)| *place)
                .collect(),
            annotations,
            #[cfg(feature = "engine")]
            queries: Vec::new(),
            #[cfg(feature = "engine")]
            calculated: None,
            severity: severity.transpose()?.unwrap_or_default(),
            messages: values.messages(values.all(v::MESSAGE))?,
        })
    }
    fn refuse_other_terms(&self, values: Values<'_>) -> Result<(), ShapeError> {
        for (property, _) in values.graph.about(values.id) {
            let Some(name) = v::local(property.as_str()) else {
                continue;
            };
            if v::OF_QUERIES.contains(&name) {
                if !self.constraints.contains(values.id) {
                    return Err(values.ill_formed(property.as_str(), IllFormed::NoConstraint));
                }
                continue;
            }
            if v::UNSUPPORTED.contains(&name) || Self::NOT_HERE.contains(&name) {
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
    /// The expressions of `sh:deactivated` for a shape and its parts.
    #[cfg(feature = "engine")]
    fn switches<'a>(
        &'a self,
        values: Values<'a>,
        shape: &'a Shape,
    ) -> Result<Vec<(Switched, &'a Term)>, ShapeError>
    where
        'g: 'a,
    {
        // bounded: by the statements of the shape.
        let mut switches = Vec::new();
        if let Switch::Given(node) = values.switch()? {
            switches.push((Switched::Shape, node));
        }
        let own = shape.annotations.iter().map(|one| one.switch.as_slice());
        let queries = shape.queries.iter().map(|query| query.switches.as_slice());
        for (place, nodes) in own.chain(queries).enumerate() {
            switches.extend(nodes.iter().map(|node| (Switched::Constraint(place), node)));
        }
        for (place, (_, switch)) in self.properties(values)?.into_iter().enumerate() {
            if let Switch::Given(node) = switch {
                switches.push((Switched::Property(place), node));
            }
        }
        Ok(switches)
    }
    /// The property shapes that a shape has, without those that are always out of use.
    fn properties(&self, values: Values<'g>) -> Result<Vec<(ShapeIndex, Switch<'g>)>, ShapeError> {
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
            let switch = self.annotations.switch(values, v::PROPERTY, value)?;
            if !matches!(switch, Switch::Off) {
                properties.extend(self.place(value).map(|place| (place, switch)));
            }
        }
        Ok(properties)
    }
}
