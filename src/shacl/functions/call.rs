//! Expressions that call a function of the shapes graph.
use super::declared::{Body, Function};
use crate::shacl::{
    IllFormed, ShapeError, ShapeProblem,
    expression::{Expression, Part, Reading},
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{ArgumentKey, ExpressionForm, VariableName};
use std::{cell::Cell, collections::HashMap};

type Form = ExpressionForm<Term>;

/// What has a value where an expression stands. The focus node always has.
#[derive(Clone, Copy)]
pub(in crate::shacl) enum Scope<'a> {
    /// Nothing else.
    FocusNode,
    /// `value` as well: the value node that a constraint is about.
    ValueNode,
    /// The members of a list, in the body of a function that takes one.
    Members,
    /// The expressions for the parameters of a function, in its body.
    // bounded: by one expression of the shapes graph.
    Parameters(&'a HashMap<&'a str, Expression>),
}
impl Scope<'_> {
    pub fn has(self, name: &VariableName) -> bool {
        let is_value = matches!(self, Self::ValueNode) && name.as_str() == v::VALUE_NAME;
        name.is_focus_node() || is_value
    }
}
/// How much was read of one expression, or of one body.
pub(in crate::shacl) struct Progress {
    /// The expressions, each as often as a call repeats it.
    nodes: Cell<usize>,
    /// How much deeper it could be at the deepest place.
    left: Cell<usize>,
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            nodes: Cell::new(0),
            left: Cell::new(Expression::MAX_DEPTH),
        }
    }
}
impl Progress {
    /// Count one more expression. `false` if there are too many.
    pub fn goes_on(&self, left: usize) -> bool {
        self.nodes.set(self.nodes.get() + 1);
        self.reaches(left);
        self.nodes.get() <= Expression::MAX_NODES
    }
    fn reaches(&self, left: usize) {
        self.left.set(self.left.get().min(left));
    }
}
/// The functions around a place in a body, from the inside.
#[derive(Clone, Copy)]
pub(in crate::shacl) struct Open<'a> {
    function: &'a Iri<String>,
    around: Option<&'a Self>,
}
impl<'g> Reading<'g, '_> {
    /// The functions from this one to the place where it is called again.
    fn circle(&self, function: &Iri<String>) -> Option<Vec<Iri<String>>> {
        // bounded: by the depth of an expression.
        let mut names = vec![function.clone()];
        let mut next = self.open;
        while let Some(open) = next {
            names.push(open.function.clone());
            if open.function == function {
                names.reverse();
                return Some(names);
            }
            next = open.around;
        }
        None
    }
    /// Read the body of a function that is called here.
    fn body(
        self,
        function: &Function<'g>,
        scope: Scope<'_>,
        progress: &Progress,
        depth: usize,
    ) -> Result<Expression, ShapeError> {
        if let Some(names) = self.circle(function.iri) {
            let problem = ShapeProblem::RecursiveFunction(names);
            return Err(function.values.error(v::BODY, problem));
        }
        let open = Open {
            function: function.iri,
            around: self.open,
        };
        let inside = Reading {
            owner: function.values,
            known: self.known,
            scope,
            progress,
            open: Some(&open),
        };
        inside.read(v::BODY, function.values.required(v::BODY)?, depth)
    }
    /// Make sure that the body of a function with a list was read.
    pub(super) fn know_body(self, function: &Function<'g>, depth: usize) -> Result<(), ShapeError> {
        function.check()?;
        if function.body.get().is_none() {
            let progress = Progress::default();
            progress.left.set(depth);
            let expression = self.body(function, Scope::Members, &progress, depth)?;
            let height = depth - progress.left.get();
            let is_new = function.body.set(Body { expression, height }).is_ok();
            debug_assert!(is_new, "a function that needs itself is refused");
        }
        let height = function.body.get().map_or(0, |body| body.height);
        let left = depth.checked_sub(height);
        let left = left.ok_or_else(|| function.values.error(v::BODY, ShapeProblem::TooLarge))?;
        self.progress.reaches(left);
        Ok(())
    }
    /// The body of a function with expressions for its parameters.
    pub(super) fn with_parameters(
        self,
        function: &Function<'g>,
        given: &HashMap<&str, Expression>,
        depth: usize,
    ) -> Result<Expression, ShapeError> {
        function.check()?;
        self.body(function, Scope::Parameters(given), self.progress, depth)
    }
}
impl<'g> Part<'g, '_> {
    /// The call of a function that the shapes graph has. `None` if it is none.
    pub(in crate::shacl) fn call(
        &self,
        about: &'g [(Iri<String>, Term)],
    ) -> Result<Option<Form>, ShapeError> {
        let owner: Values<'g> = self.reader.owner;
        let known = self.reader.known;
        let is_part = |is_known: &dyn Fn(&Iri<String>) -> bool| {
            let other = about.iter().find(|(name, _)| !is_known(name));
            other.map_or(Ok(()), |(other, _)| {
                Err(owner.ill_formed(other.as_str(), IllFormed::NoPart))
            })
        };
        let list = |(name, node): &'g (Iri<String>, Term)| {
            known.list(name.as_str()).map(|function| (function, node))
        };
        if let Some((function, arguments)) = about.iter().find_map(list) {
            let name = function.iri.as_str();
            is_part(&|other| other == function.iri)?;
            if about.len() > 1 {
                return Err(owner.ill_formed(name, IllFormed::SeveralValues));
            }
            let arguments = self.arguments(name, arguments)?;
            self.reader.know_body(function, self.depth)?;
            return Ok(Some(Form::CustomList {
                function: function.iri.clone(),
                arguments,
            }));
        }
        let mut keys = about.iter();
        let Some(function) = keys.find_map(|(name, _)| known.by_key(name.as_str())) else {
            return Ok(None);
        };
        function.check()?;
        is_part(&|other| function.parameters.contains(&other))?;
        // They do not see the variables around the call.
        let arguments = Part {
            reader: Reading {
                scope: Scope::FocusNode,
                ..self.reader
            },
            ..*self
        };
        let mut given = HashMap::new();
        for parameter in &function.parameters {
            let parameter = parameter.as_str();
            if let Some(expression) = arguments.optional(parameter)? {
                given.insert(parameter, *expression);
            }
        }
        let body = self.reader.with_parameters(function, &given, self.depth)?;
        Ok(Some(body.into_parts().1))
    }
    /// An argument of the function whose body this is a part of.
    pub(in crate::shacl) fn argument(&self) -> Result<Form, ShapeError> {
        let owner = self.reader.owner;
        let key = self.key(v::ARG)?;
        let is_whole = |text: &str| {
            let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
            !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
        };
        let number = owner.typed(key, v::XSD_INTEGER).map(str::trim);
        let is_number = number.is_some_and(is_whole);
        if !is_number && !matches!(key, Term::Iri(_)) {
            return Err(owner.ill_formed(v::ARG, IllFormed::NotA("xsd:integer, or an IRI")));
        }
        Ok(match (self.reader.scope, key) {
            (Scope::Members, Term::Literal(_)) => Form::Arg(ArgumentKey::Position(key.clone())),
            (Scope::Parameters(given), Term::Iri(name)) => match given.get(name.as_str()) {
                Some(expression) => expression.clone().into_parts().1,
                None => Form::Empty,
            },
            _ => Form::Empty,
        })
    }
}
