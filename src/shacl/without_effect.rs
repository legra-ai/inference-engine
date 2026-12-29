//! Parts of expressions that give nothing. SHACL allows them, but they are likely to be mistakes.
use super::{
    Shape, Switched,
    functions::Known,
    sparql::{Ignored, IgnoredReason},
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;

impl Ignored {
    /// The expressions for target nodes that nothing is stated about. That is no mistake, but
    /// it is likely to be one.
    pub(super) fn empty_targets(values: Values<'_>) -> impl Iterator<Item = Self> {
        let nodes = values.target_expressions();
        let nodes = nodes.filter(move |node| values.is_empty_expression(node));
        nodes.map(move |_| Self {
            shape: values.id.clone(),
            component: Iri::<String>::known(v::TARGET_NODE),
            reason: IgnoredReason::NoTarget,
        })
    }
    /// The variables and arguments of its expressions that have no value there. That is no mistake either.
    pub(super) fn unknown_variables<'g>(
        known: &Known<'g>,
        values: Values<'g>,
        shape: &Shape,
        switches: &[(Switched, &'g Term)],
    ) -> Vec<Self> {
        let derived = v::DERIVED.map(|property| values.all(property).map(move |n| (property, n)));
        let targets = values.target_expressions();
        let targets = targets.map(|node| (v::TARGET_NODE, node));
        let switches = switches.iter().map(|(_, node)| (v::DEACTIVATED, *node));
        let constraints = shape.queries.iter().filter_map(|query| {
            let property = query.body.kind().of_expression()?;
            Some((property, query.source.as_ref()?))
        });
        let all = derived.into_iter().flatten().chain(targets);
        let all = all.chain(switches).chain(constraints);
        // bounded: by the statements of the shapes graph.
        all.flat_map(|named| known.without_value(values, named))
            .collect()
    }
}
