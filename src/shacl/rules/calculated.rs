//! What shapes calculate: values, target nodes, and what is out of use.
use super::{calculation::CalculatedNodes, rule::RuleReader};
use crate::shacl::{
    IllFormed, ShapeError, ShapesGraph, sparql::QueryReader, values::Values, vocabulary as v,
};
use rdf_structural_model::Term;
use std::collections::HashSet;

/// What a shape calculates with node expressions.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CalculatedValues {
    /// `sh:values`
    pub always: Option<CalculatedNodes>,
    /// `sh:defaultValue`, for a focus node without any value.
    pub otherwise: Option<CalculatedNodes>,
    /// Those of `sh:targetNode`. Their focus node is the shape.
    // bounded: by the statements of the shape, as the other ones.
    pub targets: Vec<CalculatedNodes>,
    /// Those of `sh:deactivated`.
    pub switches: Vec<(Switched, CalculatedNodes)>,
}
/// What is out of use for a focus node if an expression says so.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Switched {
    Shape,
    /// The constraint at this place, queries included.
    Constraint(usize),
    /// The property shape at this place of those that the shape has.
    Property(usize),
}
impl CalculatedValues {
    /// Those of a shape. `derived` are the properties for which any shape calculates values.
    pub(in crate::shacl) fn read<'g>(
        shape: Values<'g>,
        switches: &[(Switched, &'g Term)],
        derived: &HashSet<&'g str>,
        queries: &QueryReader<'g>,
    ) -> Result<Option<Self>, ShapeError> {
        let read = |named| CalculatedNodes::read(shape, named, derived, queries);
        let [always, otherwise] = v::DERIVED.map(|property| {
            let Some(node) = shape.one(property)? else {
                return Ok(None);
            };
            if !matches!(shape.one(v::PATH)?, Some(Term::Iri(_))) {
                return Err(shape.ill_formed(property, IllFormed::OnlyForPredicates));
            }
            read((property, node)).map(Some)
        });
        let targets = shape.target_expressions();
        // Nothing is stated about some of them, so they give nothing.
        let targets = targets.filter(|node| !shape.is_empty_expression(node));
        let targets = targets.map(|node| read((v::TARGET_NODE, node)));
        let switches = switches.iter();
        let switches =
            switches.map(|(switched, node)| Ok((*switched, read((v::DEACTIVATED, node))?)));
        let calculated = Self {
            always: always?,
            otherwise: otherwise?,
            targets: targets.collect::<Result<_, _>>()?,
            switches: switches.collect::<Result<_, ShapeError>>()?,
        };
        let has_some = calculated.all().next().is_some();
        Ok(has_some.then_some(calculated))
    }
    /// The properties for which the shapes of a graph calculate values.
    pub(in crate::shacl) fn properties(graph: &ShapesGraph) -> HashSet<&str> {
        RuleReader::derived(graph)
    }
    /// All of them, with the property that has each.
    pub fn all(&self) -> impl Iterator<Item = (&'static str, &CalculatedNodes)> {
        let values = v::DERIVED.into_iter().zip([&self.always, &self.otherwise]);
        let values = values.filter_map(|(property, nodes)| Some((property, nodes.as_ref()?)));
        let targets = self.targets.iter().map(|nodes| (v::TARGET_NODE, nodes));
        let switches = self
            .switches
            .iter()
            .map(|(_, nodes)| (v::DEACTIVATED, nodes));
        values.chain(targets).chain(switches)
    }
}
