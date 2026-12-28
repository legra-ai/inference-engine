//! Which nodes conform to a shape, checked node by node.
use super::{
    Reference,
    cases::{Shape, condition::Constraint},
};
use oxigraph::model::Term as OxTerm;

impl Shape {
    pub fn conforms(&self, node: &OxTerm, facts: &Reference) -> bool {
        if self.deactivated {
            return true;
        }
        let values: Vec<_> = match self.path {
            None => vec![node.clone()],
            Some(path) => {
                let rows = facts.objects(Some(node), path).into_iter();
                rows.map(|(_, value)| value).collect()
            }
        };
        let holds = |constraint: &Constraint| constraint.holds(&values, facts);
        // The other severities make a node not conform.
        let own = self.severity == Some("Debug") || self.constraints().all(holds);
        let nested = |value| self.nested.iter().all(|shape| shape.conforms(value, facts));
        own && values.iter().all(nested)
    }
}
impl Constraint {
    fn holds(&self, values: &[OxTerm], facts: &Reference) -> bool {
        let number = |value: &OxTerm| match value {
            OxTerm::Literal(literal) => literal.value().parse().ok(),
            _ => None::<usize>,
        };
        match self {
            Self::MinCount(least) => values.len() >= *least,
            Self::MaxCount(most) => values.len() <= *most,
            Self::HasValue(wanted) => values.iter().any(|value| value.to_string() == *wanted),
            Self::In(known) => values
                .iter()
                .all(|value| known.contains(&value.to_string())),
            Self::Class(class) => {
                let instances = facts.instances(class);
                values
                    .iter()
                    .all(|value| instances.contains(&value.to_string()))
            }
            Self::Kind(kind) => values.iter().all(|value| {
                kind.contains(match value {
                    OxTerm::NamedNode(_) => "IRI",
                    OxTerm::Literal(_) => "Literal",
                    _ => "BlankNode",
                })
            }),
            Self::MinInclusive(least) => values
                .iter()
                .all(|value| number(value).is_some_and(|value| value >= *least)),
        }
    }
}
