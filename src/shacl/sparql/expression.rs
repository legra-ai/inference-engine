//! Constraints that are node expressions (SHACL 1.2 Node Expressions, 16 November 2026).
use super::{MessageTemplate, QueryBody, QueryConstraint, QueryReader};
use crate::shacl::{
    ShapeError,
    annotation::{Annotations, Declared},
    rules::{CalculatedList, CalculatedNodes},
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use std::collections::HashSet;

impl<'g> QueryReader<'g> {
    /// The values of `sh:expression` and `sh:nodeByExpression`, without those that are always out of use.
    pub fn expressions(
        &self,
        shape: Values<'g>,
        annotations: &Annotations<'g>,
        derived: &HashSet<&'g str>,
    ) -> Result<Vec<QueryConstraint>, ShapeError> {
        // bounded: by the statements of the shape.
        let mut found = Vec::new();
        let nodes = |kind| shape.all(kind).map(move |node| (kind, node));
        for (kind, node) in nodes(v::EXPRESSION).chain(nodes(v::NODE_BY_EXPRESSION)) {
            let declared = Declared::by(kind, node, ());
            let Some(annotation) = annotations.about(shape, &declared)? else {
                continue;
            };
            let (component, body, prebound) = if kind == v::EXPRESSION {
                let list = CalculatedList::read(shape, (kind, node), derived, self)?;
                let body = QueryBody::Expression(list);
                (v::EXPRESSION_COMPONENT, body, CalculatedList::prebound())
            } else {
                let nodes = CalculatedNodes::read(shape, (kind, node), derived, self)?;
                let body = QueryBody::NodeShapes(nodes);
                let prebound = CalculatedNodes::prebound();
                (v::NODE_BY_EXPRESSION_COMPONENT, body, prebound)
            };
            let messages = annotation.messages.into_iter();
            found.push(QueryConstraint {
                component: Iri::<String>::known(component),
                source: Some(node.clone()),
                body,
                prebound,
                severity: annotation.severity,
                messages: messages.map(MessageTemplate::plain).collect(),
                switches: annotation.switch.into_iter().collect(),
            });
        }
        Ok(found)
    }
}
