//! Node expressions of the shapes graph, as far as rules can have them.
use super::{
    IllFormed, ShapeError, ShapeProblem,
    functions::{Known, Open, Progress, Scope},
    operation::Operation,
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{
    Aggregate, ConstantList, ExpressionForm, IfBranches, NodeExpression, ShaclPath, SparqlFunction,
    VariableName,
};

/// An expression that calculates nodes.
pub(super) type Expression = NodeExpression<Term>;
/// An expression inside another one, as the model has it.
type Inner = Box<Expression>;
type Read<T> = Result<T, ShapeError>;

/// Reads the expressions that belong to one node, such as a rule.
#[derive(Clone, Copy)]
pub(super) struct ExpressionReader<'g, 'k> {
    /// The node, for messages.
    pub owner: Values<'g>,
    pub known: &'k Known<'g>,
    pub scope: Scope<'k>,
}
impl<'g> ExpressionReader<'g, '_> {
    /// The expression that is the value of a property, if there is one.
    pub fn value(self, property: &str) -> Read<Option<Expression>> {
        let value = self.owner.one(property)?;
        value
            .map(|node| self.expression(property, node))
            .transpose()
    }
    /// The expression that a value of a property is.
    pub fn expression(self, property: &str, node: &'g Term) -> Read<Expression> {
        let reading = Reading {
            owner: self.owner,
            known: self.known,
            scope: self.scope,
            progress: &Progress::default(),
            open: None,
        };
        reading.read(property, node, Expression::MAX_DEPTH)
    }
}
/// Reads one expression, or the body of a function that it calls.
#[derive(Clone, Copy)]
pub(super) struct Reading<'g, 'a> {
    pub owner: Values<'g>,
    pub known: &'a Known<'g>,
    pub scope: Scope<'a>,
    pub progress: &'a Progress,
    /// The functions whose bodies it is in.
    pub open: Option<&'a Open<'a>>,
}
impl<'g> Reading<'g, '_> {
    fn too_large(self, property: &str) -> ShapeError {
        self.owner.error(property, ShapeProblem::TooLarge)
    }
    fn constant(self, property: &str, node: &Term) -> Read<Term> {
        match node {
            Term::BlankNode(_) => Err(self.owner.ill_formed(property, IllFormed::NoExpression)),
            // A list has constants only, and this is none.
            Term::Iri(iri) if iri.as_str() == v::THIS => {
                Err(self.owner.error(v::THIS, ShapeProblem::Unsupported))
            }
            constant => Ok(constant.clone()),
        }
    }
    /// `depth` is how deep it can be nested. It can contain itself, and the calls need a stack.
    pub fn read(self, property: &str, node: &'g Term, depth: usize) -> Read<Expression> {
        if !self.progress.goes_on(depth) {
            return Err(self.too_large(property));
        }
        match node {
            Term::BlankNode(_) => {}
            // The draft reads any IRI as itself. But its vocabulary has this one, as deprecated,
            // and rules with it mean the focus node.
            Term::Iri(iri) if iri.as_str() == v::THIS => {
                let name = VariableName::try_new("focusNode").expect("the name is valid");
                let variable = Expression::try_new(ExpressionForm::Var(name));
                return variable.map_err(|_| self.too_large(property));
            }
            _ => return Ok(Expression::constant(node.clone())),
        }
        let Some(depth) = depth.checked_sub(1) else {
            return Err(self.too_large(property));
        };
        let form = self.form(property, node, depth)?;
        Expression::try_new(form).map_err(|_| self.too_large(property))
    }
    fn form(self, property: &str, node: &'g Term, depth: usize) -> Read<ExpressionForm<Term>> {
        type Form = ExpressionForm<Term>;
        let about = self.owner.graph.about(node);
        if about.is_empty() {
            // `[]` gives nothing by definition, so nobody needs it. It is more likely that the
            // shapes graph lacks what makes it an expression.
            return Err(self.owner.error(property, ShapeProblem::NothingKnown));
        }
        let part = Part {
            reader: self,
            // Errors name the owner, which people can find.
            node,
            depth,
        };
        let has = |name: &&str| about.iter().any(|(known, _)| known.as_str() == *name);
        if has(&v::FIRST) {
            let members = self.owner.list(property, node)?.into_iter();
            let members = members.map(|member| self.constant(property, member));
            let mut members = members.collect::<Read<Vec<_>>>()?;
            let rest = members.split_off(1);
            let first = members.remove(0);
            return Ok(Form::List(ConstantList::new(first, rest)));
        }
        let function = |(name, node): &'g (Iri<String>, Term)| {
            SparqlFunction::from_iri(name.as_str()).map(|function| (function, node))
        };
        if let Some((function, arguments)) = about.iter().find_map(function) {
            let name = function.as_iri();
            if let Some((other, _)) = about.iter().find(|(other, _)| other.as_str() != name) {
                return Err(self.owner.ill_formed(other.as_str(), IllFormed::NoPart));
            }
            if about.len() > 1 {
                return Err(self.owner.ill_formed(name, IllFormed::SeveralValues));
            }
            let arguments = part.arguments(name, arguments)?;
            let Some(operation) = Operation::of(function) else {
                return Err(self.owner.error(name, ShapeProblem::Unsupported));
            };
            if !operation.takes(arguments.len()) {
                return Err(self.owner.ill_formed(name, IllFormed::Arguments));
            }
            return Ok(Form::Sparql {
                function,
                arguments,
            });
        }
        let Some((key, others)) = Part::FORMS.iter().find(|(key, _)| has(key)) else {
            let unknown = || {
                let unknown = about[0].0.as_str();
                self.owner.error(unknown, ShapeProblem::Unsupported)
            };
            return part.call(about)?.ok_or_else(unknown);
        };
        let known = |name: &str| name == *key || others.contains(&name);
        if let Some((other, _)) = about.iter().find(|(name, _)| !known(name.as_str())) {
            return Err(self.owner.ill_formed(other.as_str(), IllFormed::NoPart));
        }
        Ok(match *key {
            v::VAR => match part.variable()? {
                name if self.scope.has(&name) => Form::Var(name),
                // A name without a value gives nothing.
                _ => Form::Empty,
            },
            v::ARG => part.argument()?,
            v::PATH_VALUES => Form::PathValues {
                path: part.path()?,
                path_node: None,
                focus_node: part.optional(v::FOCUS_NODE)?,
            },
            v::EXISTS => Form::Exists(part.required(key)?),
            v::DISTINCT => Form::Distinct(part.required(key)?),
            v::INSTANCES_OF => Form::InstancesOf(part.required(key)?),
            v::COUNT | v::SUM | v::MIN | v::MAX => Form::Aggregate {
                aggregate: match *key {
                    v::COUNT => Aggregate::Count,
                    v::SUM => Aggregate::Sum,
                    v::MIN => Aggregate::Min,
                    _ => Aggregate::Max,
                },
                input: part.required(key)?,
            },
            v::CONCAT => Form::Concat(part.members(key)?),
            _ => Form::If {
                condition: part.required(key)?,
                branches: part.branches()?,
            },
        })
    }
}

/// A blank node that is an expression with parts.
pub(super) struct Part<'g, 'a> {
    pub reader: Reading<'g, 'a>,
    pub node: &'g Term,
    pub depth: usize,
}
impl<'g> Part<'g, '_> {
    /// The property that says which expression it is, and the others that it can have.
    const FORMS: [(&'static str, &'static [&'static str]); 12] = [
        (v::VAR, &[]),
        (v::ARG, &[]),
        (v::PATH_VALUES, &[v::FOCUS_NODE]),
        (v::EXISTS, &[]),
        (v::IF, &[v::THEN, v::ELSE]),
        (v::DISTINCT, &[]),
        (v::CONCAT, &[]),
        (v::COUNT, &[]),
        (v::SUM, &[]),
        (v::MIN, &[]),
        (v::MAX, &[]),
        (v::INSTANCES_OF, &[]),
    ];

    fn one(&self, property: &str) -> Read<Option<&'g Term>> {
        let owner = self.reader.owner;
        let mut all = owner.graph.objects(self.node, property);
        let first = all.next();
        match all.next() {
            Some(_) => Err(owner.ill_formed(property, IllFormed::SeveralValues)),
            None => Ok(first),
        }
    }
    pub fn key(&self, property: &str) -> Read<&'g Term> {
        let missing = || self.reader.owner.ill_formed(property, IllFormed::Missing);
        self.one(property)?.ok_or_else(missing)
    }
    fn child(&self, property: &str, node: &'g Term) -> Read<Inner> {
        self.reader.read(property, node, self.depth).map(Box::new)
    }
    pub fn optional(&self, property: &str) -> Read<Option<Inner>> {
        let value = self.one(property)?;
        value.map(|node| self.child(property, node)).transpose()
    }
    fn required(&self, property: &str) -> Read<Inner> {
        self.child(property, self.key(property)?)
    }
    /// What a function gets: the members of a list, or else one node.
    pub fn arguments(&self, property: &str, node: &'g Term) -> Read<Vec<Inner>> {
        let mut first = self.reader.owner.graph.objects(node, v::FIRST);
        if v::is(node, v::NIL) || first.next().is_some() {
            return self.listed(property, node);
        }
        Ok(vec![self.child(property, node)?])
    }
    fn members(&self, property: &str) -> Read<Vec<Inner>> {
        self.listed(property, self.key(property)?)
    }
    fn listed(&self, property: &str, list: &'g Term) -> Read<Vec<Inner>> {
        let members = self.reader.owner.list(property, list)?.into_iter();
        members.map(|member| self.child(property, member)).collect()
    }
    fn branches(&self) -> Read<IfBranches<Inner>> {
        match (self.optional(v::THEN)?, self.optional(v::ELSE)?) {
            (Some(then), Some(otherwise)) => Ok(IfBranches::Both { then, otherwise }),
            (Some(then), None) => Ok(IfBranches::Then(then)),
            (None, Some(otherwise)) => Ok(IfBranches::Else(otherwise)),
            (None, None) => Err(self.reader.owner.ill_formed(v::THEN, IllFormed::Missing)),
        }
    }
    fn variable(&self) -> Read<VariableName> {
        let owner = self.reader.owner;
        let name = owner.typed(self.key(v::VAR)?, v::XSD_STRING);
        let name = name.and_then(|name| VariableName::try_new(name).ok());
        name.ok_or_else(|| owner.ill_formed(v::VAR, IllFormed::NotA("name of type xsd:string")))
    }
    fn path(&self) -> Read<ShaclPath> {
        let owner = self.reader.owner;
        let path = owner.property_path(v::PATH_VALUES, self.key(v::PATH_VALUES)?)?;
        // The values that a shape calculates count as well, but only for a single property.
        if let ShaclPath::Predicate(iri) = &path
            && self.reader.known.derived.contains(iri.as_str())
        {
            return Err(owner.error(v::PATH_VALUES, ShapeProblem::ReadsCalculated(iri.clone())));
        }
        Ok(path)
    }
}
