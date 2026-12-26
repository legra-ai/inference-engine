//! Rule templates: queries with parameters.
use crate::shacl::{
    IllFormed, ShapeError, ShapeProblem, declared_parameter::DeclaredParameter, values::Values,
};
use crate::sparql_rl::{BoundValue, Variable};
use rdf_structural_model::Term;

/// The parameters of one rule.
#[derive(Default)]
pub(super) struct Arguments {
    // bounded: by the statements of the template.
    pub values: Vec<(Variable, BoundValue)>,
    /// Those that the rule leaves out.
    pub missing: Vec<Variable>,
}
impl Arguments {
    /// What a rule has for the parameters of its template.
    pub fn of(rule: Values<'_>, template: Values<'_>) -> Result<Self, ShapeError> {
        let mut arguments = Self::default();
        for parameter in DeclaredParameter::all(template)? {
            let path = parameter.path.as_str();
            match rule.one(path)? {
                Some(Term::Iri(iri)) => {
                    let value = BoundValue::Iri(iri.clone());
                    arguments.values.push((parameter.variable, value));
                }
                Some(Term::Literal(literal)) => {
                    let value = BoundValue::Literal(literal.clone());
                    arguments.values.push((parameter.variable, value));
                }
                Some(_) => return Err(rule.error(path, ShapeProblem::Unsupported)),
                None if parameter.is_optional => arguments.missing.push(parameter.variable),
                None => return Err(rule.ill_formed(path, IllFormed::Missing)),
            }
        }
        Ok(arguments)
    }
}
