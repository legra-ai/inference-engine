//! The shapes that rules name as conditions, with all that they can need.
use super::Reader;
#[cfg(feature = "engine")]
use crate::shacl::vocabulary as v;
use crate::shacl::{ShapeError, Shapes, ShapesGraph};
use rdf_structural_model::Term;
use std::collections::HashSet;

impl<'g> Reader<'g> {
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
                all_take_part: true,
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
}
