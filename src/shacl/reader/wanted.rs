//! The shapes that rules name as conditions, with all that they can need.
use super::Reader;
use crate::shacl::{ShapeError, Shapes, ShapesGraph, discovery::Kinds, vocabulary as v};
use rdf_structural_model::Term;
use std::collections::HashSet;

/// The shapes that somebody asked for, and those that they refer to.
#[derive(Default)]
pub(super) struct Asked<'g> {
    // bounded: by the statements of the shapes graph.
    pub shapes: HashSet<&'g Term>,
    /// Whether an expression of one of them can give any shape, so that all are read.
    needs_all: bool,
}
impl<'g> Asked<'g> {
    /// Find them, and give all shapes that have to be read.
    fn find(
        &mut self,
        graph: &'g ShapesGraph,
        kinds: &Kinds<'g>,
        conditions: impl IntoIterator<Item = &'g Term>,
    ) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found = Vec::new();
        let shapes = conditions.into_iter();
        let shapes = shapes.flat_map(|shape| kinds.of_condition(graph, shape));
        found.extend(shapes.filter(|shape| self.shapes.insert(*shape)));
        let mut place = 0;
        while let Some(shape) = found.get(place).copied() {
            place += 1;
            let mut nested = graph.referred_by(shape);
            // Those can be in a shape that nobody asked for.
            if graph.objects(shape, v::QUALIFIED_DISJOINT).next().is_some() {
                nested.extend(graph.siblings(shape));
            }
            // Any of them can be a condition.
            let nested = nested
                .into_iter()
                .flat_map(|shape| kinds.of_condition(graph, shape));
            found.extend(nested.filter(|shape| self.shapes.insert(*shape)));
            #[cfg(feature = "engine")]
            if graph.objects(shape, v::NODE_BY_EXPRESSION).next().is_some() {
                self.needs_all = true;
            }
        }
        if self.needs_all {
            let others = kinds.shapes(graph).into_iter();
            found.extend(others.filter(|shape| !self.shapes.contains(shape)));
        }
        found
    }
    /// The error, with the reason why this shape is read if nobody asked for it.
    fn explained(&self, error: ShapeError) -> ShapeError {
        #[cfg(feature = "engine")]
        if self.needs_all && !self.shapes.contains(error.shape().id()) {
            return error.can_be_needed();
        }
        error
    }
}
impl<'g> Reader<'g> {
    /// For the shapes that these conditions stand for, and those that they refer to.
    pub fn from(
        graph: &'g ShapesGraph,
        conditions: impl IntoIterator<Item = &'g Term>,
    ) -> Result<Self, ShapeError> {
        let mut asked = Asked::default();
        match Self::of(graph, |kinds| asked.find(graph, kinds, conditions)) {
            Ok(reader) => Ok(Self {
                asked: Some(asked),
                ..reader
            }),
            Err(error) => Err(asked.explained(error)),
        }
    }
    /// The shapes, if those that somebody asked for can be used, and all others are well-formed.
    pub fn read_all(&self) -> Result<Shapes, ShapeError> {
        let read = || {
            let shapes = self.read()?;
            #[cfg(feature = "engine")]
            shapes.check_queries()?;
            Ok(shapes)
        };
        read().map_err(|error| match &self.asked {
            Some(asked) => asked.explained(error),
            None => error,
        })
    }
}
