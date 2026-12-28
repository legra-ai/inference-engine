#[cfg(feature = "engine")]
use super::{
    DisallowedSeverities,
    rules::{CalculatedValues, Switched},
    sparql::{Ignored, IgnoredReason, QueryReader},
};
use super::{
    Entailment, IllFormed, Shape, ShapeError, ShapeIndex, ShapeProblem, ShapeTarget, Shapes,
    ShapesGraph,
    annotation::Annotations,
    by_types::ByTypes,
    discovery::Kinds,
    error::Role,
    other_terms::OtherTerms,
    recursion::Recursion,
    values::{Switch, Values},
    vocabulary as v,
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
    /// Whether each shape is one that somebody asked for, or that such a one refers to.
    all_take_part: bool,
    /// The shapes that are not deactivated, and their places.
    // bounded: by the statements of the shapes graph, as is the map.
    active: Vec<&'g Term>,
    places: HashMap<&'g Term, Option<ShapeIndex>>,
    entailments: Vec<Entailment>,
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
    /// For all shapes of the graph.
    pub fn new(graph: &'g ShapesGraph) -> Result<Self, ShapeError> {
        Self::of(graph, |kinds| kinds.shapes(graph))
    }
    /// For the shapes that these conditions stand for, and those that they refer to.
    pub fn from(
        graph: &'g ShapesGraph,
        conditions: impl IntoIterator<Item = &'g Term>,
    ) -> Result<Self, ShapeError> {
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
            }
            found
        });
        reader.map(|reader| Self {
            all_take_part: true,
            ..reader
        })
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
            all_take_part: false,
            constraints: HashSet::new(),
            active: Vec::new(),
            places: HashMap::new(),
            entailments: Vec::new(),
            annotations: Annotations::new(graph),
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
    /// Whether a node is a shape that is always out of use.
    #[cfg(feature = "engine")]
    pub fn is_deactivated(&self, id: &Term) -> bool {
        self.places.get(id).is_some_and(Option::is_none)
    }
    /// The place of a node, if it is a shape in use.
    #[cfg(feature = "engine")]
    pub fn place_of(&self, id: &Term) -> Option<usize> {
        self.places.get(id).copied().flatten().map(|place| place.0)
    }
    /// Whether a statement of a node has an effect.
    #[cfg(feature = "engine")]
    pub fn switch(
        &self,
        id: &'g Term,
        property: &str,
        value: &Term,
    ) -> Result<Switch<'g>, ShapeError> {
        self.annotations.switch(self.values(id), property, value)
    }
    /// Whether the shapes can be used without a property shape, until a node needs it. If a shape
    /// is closed by types, the classes of any node can need it, and nobody would know.
    fn can_wait(&self, property_shape: &Term) -> bool {
        #[cfg(feature = "engine")]
        return self.graph.undescribed(property_shape).is_some() && !self.graph.closes_by_types();
        #[cfg(not(feature = "engine"))]
        {
            let _ = property_shape;
            false
        }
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
        let mut others = OtherTerms::new(self.all_take_part);
        for id in &self.active {
            let is_constraint = self.constraints.contains(id);
            others.add(ShapeIndex(shapes.len()), self.values(id), is_constraint)?;
            #[cfg_attr(not(feature = "engine"), allow(unused_mut))]
            let mut shape = self.shape(id)?;
            #[cfg(feature = "engine")]
            {
                let values = self.values(id);
                let path = shape.path.as_ref();
                let queries = self.queries.of_shape(values, path, &self.annotations)?;
                shape.queries = queries.constraints;
                others.ignored.extend(queries.ignored);
                others.ignored.extend(Self::empty_targets(values));
                shape.calculated = self.calculated(values, &shape)?;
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
        let unsupported = others.finish(&shapes)?;
        #[cfg(feature = "engine")]
        others.look_elsewhere(self.graph, |node| self.places.contains_key(node));
        #[cfg(feature = "engine")]
        let incomplete = self.undescribed(&mut others.ignored)?;
        Ok(Shapes {
            unsupported,
            shapes,
            hierarchy: self.graph.hierarchy(),
            by_types: ByTypes::new(self.graph, &self.kinds),
            entailments: self.entailments.clone(),
            #[cfg(feature = "engine")]
            ignored: others.ignored,
            #[cfg(feature = "engine")]
            incomplete,
            #[cfg(feature = "engine")]
            disallowed: DisallowedSeverities::default(),
        })
    }
    fn shape(&self, id: &'g Term) -> Result<Shape, ShapeError> {
        let values = self.values(id);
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
    /// What a shape calculates with node expressions.
    #[cfg(feature = "engine")]
    fn calculated(
        &self,
        values: Values<'g>,
        shape: &Shape,
    ) -> Result<Option<CalculatedValues>, ShapeError> {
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
        CalculatedValues::read(values, &switches, &self.derived, &self.queries)
    }
    /// The expressions for target nodes that nothing is stated about. That is no mistake, but
    /// it is likely to be one.
    #[cfg(feature = "engine")]
    fn empty_targets(values: Values<'g>) -> impl Iterator<Item = Ignored> {
        let nodes = values.target_expressions();
        let nodes = nodes.filter(move |node| values.is_empty_expression(node));
        nodes.map(move |_| Ignored {
            shape: values.id.clone(),
            component: Iri::<String>::known(v::TARGET_NODE),
            reason: IgnoredReason::NoTarget,
        })
    }
    /// The property shapes that a shape has, without those that are always out of use.
    fn properties(&self, values: Values<'g>) -> Result<Vec<(ShapeIndex, Switch<'g>)>, ShapeError> {
        // bounded: by the statements of the shape.
        let mut properties = Vec::new();
        for value in values.all(v::PROPERTY) {
            if self.graph.objects(value, v::PATH).next().is_none() {
                if self.can_wait(value) {
                    continue;
                }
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
