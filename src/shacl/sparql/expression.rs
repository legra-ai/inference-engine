//! Constraints that are node expressions (SHACL 1.2 Node Expressions, 16 November 2026).
use super::{MessageTemplate, QueryBody, QueryConstraint, QueryReader};
use crate::shacl::{
    ShapeError,
    annotation::{Annotations, Declared},
    rules::CalculatedList,
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use std::collections::HashSet;

impl<'g> QueryReader<'g> {
    /// The values of `sh:expression`, without those that are always out of use.
    pub fn expressions(
        &self,
        shape: Values<'g>,
        annotations: &Annotations<'g>,
        derived: &HashSet<&'g str>,
    ) -> Result<Vec<QueryConstraint>, ShapeError> {
        // bounded: by the statements of the shape.
        let mut found = Vec::new();
        for node in shape.all(v::EXPRESSION) {
            let declared = Declared::by(v::EXPRESSION, node, ());
            let Some(annotation) = annotations.about(shape, &declared)? else {
                continue;
            };
            let list = CalculatedList::read(shape, (v::EXPRESSION, node), derived, self)?;
            let messages = annotation.messages.into_iter();
            found.push(QueryConstraint {
                component: Iri::<String>::known(v::EXPRESSION_COMPONENT),
                source: Some(node.clone()),
                body: QueryBody::Expression(list),
                prebound: CalculatedList::prebound(),
                severity: annotation.severity,
                messages: messages.map(MessageTemplate::plain).collect(),
                switches: annotation.switch.into_iter().collect(),
            });
        }
        Ok(found)
    }
}
