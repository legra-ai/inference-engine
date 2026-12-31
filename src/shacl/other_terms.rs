//! Terms of SHACL that shapes have and this version does not use (ADR 0028).
use super::{
    IllFormed, Shape, ShapeError, ShapeIndex, ShapeProblem, values::Values, vocabulary as v,
};
#[cfg(feature = "engine")]
use super::{
    ShapesGraph,
    sparql::{Ignored, IgnoredReason},
};
use iri_rfc3987::Iri;
use std::collections::BTreeMap;

/// What only the engine can do.
const NOT_HERE: &[&str] = if cfg!(feature = "engine") {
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

/// What shapes have that is not used.
///
/// A vocabulary can declare shapes that nothing uses, with terms that are not supported yet. That
/// is no reason to refuse the other shapes, so it depends on which shapes take part.
#[derive(Default)]
pub(super) struct OtherTerms {
    /// The shapes that somebody asked for. If there is no such list, those with targets count.
    // bounded: by the statements of the shapes graph, as all below.
    asked: Option<Vec<usize>>,
    unsupported: Vec<(ShapeIndex, ShapeError)>,
    /// Shapes whose targets are not among those of [`Shape::targets`].
    targeted: Vec<ShapeIndex>,
    #[cfg(feature = "engine")]
    pub ignored: Vec<Ignored>,
}
impl OtherTerms {
    pub fn new(asked: Option<Vec<usize>>) -> Self {
        Self {
            asked,
            ..Self::default()
        }
    }
    /// Look at the terms of the next shape. `is_constraint` is whether it is a SPARQL constraint
    /// too.
    ///
    /// # Errors
    /// SHACL does not have one of the terms, so that it is likely to be a mistake.
    pub fn add(
        &mut self,
        place: ShapeIndex,
        values: Values<'_>,
        is_constraint: bool,
    ) -> Result<(), ShapeError> {
        let mut unsupported = None;
        for (property, _) in values.graph.about(values.id) {
            let iri = property.as_str();
            let Some(name) = v::local(iri) else {
                continue;
            };
            if v::OF_QUERIES.contains(&name) {
                if !is_constraint {
                    return Err(values.ill_formed(iri, IllFormed::NoConstraint));
                }
            } else if v::UNSUPPORTED.contains(&name) || NOT_HERE.contains(&name) {
                let error = || values.error(iri, ShapeProblem::Unsupported);
                unsupported.get_or_insert_with(error);
            } else if v::SUPPORTED.contains(&name) || v::DESCRIPTIVE.contains(&name) {
            } else if v::ELSEWHERE.contains(&name) {
                self.elsewhere(values, property)?;
            } else {
                return Err(values.ill_formed(iri, IllFormed::UnknownTerm));
            }
        }
        let mut targets = values.all(v::TARGET);
        if targets.next().is_some() || values.target_expressions().next().is_some() {
            self.targeted.push(place);
        }
        self.unsupported
            .extend(unsupported.map(|error| (place, error)));
        Ok(())
    }
    /// A term that means nothing for a shape.
    #[cfg(feature = "engine")]
    fn elsewhere(&mut self, values: Values<'_>, term: &Iri<String>) -> Result<(), ShapeError> {
        self.ignored
            .push(Ignored::term(values.id, term, IgnoredReason::NoMeaning));
        Ok(())
    }
    /// Without the engine there is nobody to tell.
    #[cfg(not(feature = "engine"))]
    #[allow(clippy::unused_self)]
    fn elsewhere(&mut self, values: Values<'_>, term: &Iri<String>) -> Result<(), ShapeError> {
        Err(values.error(term.as_str(), ShapeProblem::Unsupported))
    }
    /// Note the terms that SHACL does not have at nodes that are no shapes. Such a node can be a
    /// shape that a mistake hides.
    #[cfg(feature = "engine")]
    pub fn look_elsewhere(
        &mut self,
        graph: &ShapesGraph,
        is_shape: impl Fn(&rdf_structural_model::Term) -> bool,
    ) {
        for node in graph.subjects().filter(|node| !is_shape(node)) {
            for (property, _) in graph.about(node) {
                let name = v::local(property.as_str());
                if name.is_some_and(|name| !v::is_known(name)) {
                    self.ignored
                        .push(Ignored::term(node, property, IgnoredReason::Unknown));
                }
            }
        }
    }
    /// The shapes that cannot be used although nothing refers to them but the data, which can do
    /// so with `sh:shape`, and expressions. Each has the first term that is not supported. With the engine, a
    /// note says so.
    ///
    /// # Errors
    /// One that takes part has such a term.
    pub fn finish(&mut self, shapes: &[Shape]) -> Result<BTreeMap<usize, ShapeError>, ShapeError> {
        if self.unsupported.is_empty() {
            return Ok(BTreeMap::new());
        }
        // bounded: by the statements of the shapes graph, as all below.
        let mut takes_part = vec![false; shapes.len()];
        let mut open = self.asked.take().unwrap_or_else(|| {
            let targeted = shapes.iter().enumerate();
            let targeted = targeted.filter(|(_, shape)| !shape.targets.is_empty());
            let targeted = targeted.map(|(place, _)| place);
            let calculated = self.targeted.iter().map(|shape| shape.0);
            targeted.chain(calculated).collect()
        });
        while let Some(place) = open.pop() {
            if !std::mem::replace(&mut takes_part[place], true) {
                open.extend(shapes[place].references().map(|shape| shape.0));
            }
        }
        let mut found = BTreeMap::new();
        for (place, error) in std::mem::take(&mut self.unsupported) {
            if takes_part[place.0] {
                return Err(error);
            }
            #[cfg(feature = "engine")]
            self.ignored.push(Ignored::term(
                error.shape().id(),
                error.property(),
                IgnoredReason::NotUsed,
            ));
            found.insert(place.0, error);
            open.push(place.0);
        }
        let mut users = vec![Vec::new(); shapes.len()];
        for (user, shape) in shapes.iter().enumerate() {
            shape.references().for_each(|used| users[used.0].push(user));
        }
        while let Some(place) = open.pop() {
            for user in &users[place] {
                if !found.contains_key(user) {
                    found.insert(*user, found[&place].clone());
                    open.push(*user);
                }
            }
        }
        Ok(found)
    }
}
