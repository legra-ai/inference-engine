//! What a shapes graph says about one function.
use crate::shacl::{
    IllFormed, ShapeError, ShapeProblem, expression::Expression, values::Values, vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::cell::OnceCell;

/// The body of a function that takes a list, once it was read.
pub(in crate::shacl) struct Body {
    pub expression: Expression,
    /// How deep it is, with the functions that it calls.
    pub height: usize,
}
/// A function with a body.
pub(in crate::shacl) struct Function<'g> {
    pub values: Values<'g>,
    pub iri: &'g Iri<String>,
    /// The paths of its parameters.
    // bounded: by the statements of the shapes graph, as the keys.
    pub parameters: Vec<&'g Iri<String>>,
    /// Those that say which function an expression calls.
    pub keys: Vec<&'g Iri<String>>,
    /// Why nothing can call it.
    pub problem: Option<ShapeError>,
    /// The same for all calls, as those with a list have their arguments before it.
    pub body: OnceCell<Body>,
}
impl<'g> Function<'g> {
    pub fn new(values: Values<'g>, iri: &'g Iri<String>, needs_key: bool) -> Self {
        let mut function = Self {
            values,
            iri,
            parameters: Vec::new(),
            keys: Vec::new(),
            problem: None,
            body: OnceCell::new(),
        };
        function.problem = function.declare(needs_key).err();
        function
    }
    fn declare(&mut self, needs_key: bool) -> Result<(), ShapeError> {
        self.values.required(v::BODY)?;
        for declaration in self.values.all(v::PARAMETER) {
            let declared = Values {
                id: declaration,
                ..self.values
            };
            // Errors name the function, which people can find.
            let one = |property| {
                let several = |_| self.values.ill_formed(property, IllFormed::SeveralValues);
                declared.one(property).map_err(several)
            };
            let path = one(v::PATH)?;
            let path = path.ok_or_else(|| self.values.ill_formed(v::PATH, IllFormed::Missing))?;
            let Term::Iri(path) = path else {
                return Err(self.values.ill_formed(v::PATH, IllFormed::NoIri));
            };
            // Only a call in a query needs to know whether an argument can be missing.
            if let Some(value) = one(v::OPTIONAL)? {
                self.values.boolean(v::OPTIONAL, value)?;
            }
            let is_key = match one(v::KEY_PARAMETER)? {
                Some(value) => self.values.boolean(v::KEY_PARAMETER, value)?,
                None => false,
            };
            if self.parameters.contains(&path) {
                return Err(self.values.ill_formed(v::PARAMETER, IllFormed::Conflict));
            }
            self.parameters.push(path);
            if is_key {
                self.keys.push(path);
            }
        }
        if needs_key && self.keys.is_empty() {
            let problem = IllFormed::Missing;
            return Err(self.values.ill_formed(v::KEY_PARAMETER, problem));
        }
        Ok(())
    }
    /// # Errors
    /// Nothing can call it.
    pub fn check(&self) -> Result<(), ShapeError> {
        self.problem.clone().map_or(Ok(()), Err)
    }
    /// Another function has the key, too.
    pub fn shares(&mut self, parameter: &Iri<String>, other: &Iri<String>) {
        let problem = ShapeProblem::SharedKey {
            parameter: parameter.clone(),
            other: other.clone(),
        };
        let error = || self.values.error(v::KEY_PARAMETER, problem);
        self.problem.get_or_insert_with(error);
    }
}
