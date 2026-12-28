//! Parts of expressions that give nothing. SHACL allows them, but they are likely to be mistakes.
use super::{
    Shape, Switched,
    sparql::{Ignored, IgnoredReason},
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::HashSet;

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
    /// The variables of its expressions that have no value there. That is no mistake either.
    pub(super) fn unknown_variables(
        values: Values<'_>,
        shape: &Shape,
        switches: &[(Switched, &Term)],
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
        let unknown = all.flat_map(|(property, node)| {
            let names = values.variables_below(node).into_iter();
            let names = names.filter(move |name| match *name {
                "focusNode" => false,
                v::VALUE_NAME => property != v::EXPRESSION,
                _ => true,
            });
            names.map(move |name| Self {
                shape: values.id.clone(),
                component: Iri::<String>::known(property),
                reason: IgnoredReason::NoVariable(name.to_owned()),
            })
        });
        // bounded: by the statements of the shapes graph.
        unknown.collect()
    }
}
impl<'g> Values<'g> {
    /// The names of the variables in an expression.
    fn variables_below(self, expression: &'g Term) -> Vec<&'g str> {
        // bounded: by the statements of the shapes graph, as the other ones.
        let mut names = Vec::new();
        let mut open = vec![expression];
        let mut seen = HashSet::new();
        while let Some(node) = open.pop() {
            // What has a name is no part of the expression, but a node that it gives.
            if !matches!(node, Term::BlankNode(_)) || !seen.insert(node) {
                continue;
            }
            for (property, value) in self.graph.about(node) {
                if property.as_str() == v::VAR {
                    names.extend(self.typed(value, v::XSD_STRING));
                } else {
                    open.push(value);
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }
}
