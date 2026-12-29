//! From a shapes graph to the queries of its shapes.
use super::{
    Ignored, IgnoredReason, MessageTemplate, QueryBody, QueryConstraint, QueryKind,
    component::{Components, CustomComponent},
};
use crate::{
    shacl::{
        IllFormed, ShapeError, ShapeProblem, ShapesGraph,
        annotation::{Annotation, Annotations, Declared},
        discovery::Kinds,
        error::Role,
        prefixes::Declarations,
        values::{Switch, Values},
        vocabulary as v,
    },
    sparql_syntax::{
        ParseOptions, Path, Variable,
        query::{PathVariable, Prebound, Query, QueryForm},
    },
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::ShaclPath;
use std::collections::HashSet;

/// Reads the constraints of shapes that are queries.
pub(in crate::shacl) struct QueryReader<'g> {
    prefixes: Declarations<'g>,
    components: Components<'g>,
}
/// A shape while its queries are read.
struct Owner<'a, 'g> {
    values: Values<'g>,
    path: Option<&'a ShaclPath>,
    annotations: &'a Annotations<'g>,
}
/// The queries of one shape.
#[derive(Default)]
pub(in crate::shacl) struct Queries {
    // bounded: by the statements of the shapes graph, as is the other one.
    pub constraints: Vec<QueryConstraint>,
    pub ignored: Vec<Ignored>,
}
impl Queries {
    /// Note that the results lack what a query is to add to them.
    fn without_annotations(&mut self, shape: Values<'_>, query: &Term) {
        if shape
            .graph
            .objects(query, v::RESULT_ANNOTATION)
            .next()
            .is_some()
        {
            let term = Iri::parse_owned(v::RESULT_ANNOTATION.to_owned());
            let term = term.expect("the vocabulary has only IRIs");
            self.ignored
                .push(Ignored::term(query, &term, IgnoredReason::NotSupported));
        }
    }
}
impl<'g> QueryReader<'g> {
    pub fn new(graph: &'g ShapesGraph, kinds: &Kinds<'g>) -> Self {
        Self {
            prefixes: Declarations::new(graph, kinds),
            components: Components::new(graph, kinds),
        }
    }
    pub fn of_shape(
        &self,
        values: Values<'g>,
        path: Option<&ShaclPath>,
        annotations: &Annotations<'g>,
    ) -> Result<Queries, ShapeError> {
        let owner = Owner {
            values,
            path,
            annotations,
        };
        let mut found = Queries::default();
        for id in values.all(v::SPARQL) {
            let constraint = self.constraint(&owner, id)?;
            if constraint.is_some() {
                found.without_annotations(values, id);
            }
            found.constraints.extend(constraint);
        }
        for component in self.components.of(values)? {
            self.uses(&owner, &component, &mut found)?;
        }
        Ok(found)
    }
    /// The query that a node expression of a shape consists of. `None` for another expression.
    pub fn expression(
        &self,
        owner: Values<'g>,
        node: &'g Term,
        prebound: &Prebound,
        derived: &HashSet<&str>,
    ) -> Result<Option<Query>, ShapeError> {
        let expression = Values { id: node, ..owner };
        let kinds = [v::SELECT, v::SPARQL_EXPR];
        let mut found = kinds.into_iter();
        let Some(kind) = found.find(|kind| expression.all(kind).next().is_some()) else {
            return Ok(None);
        };
        // Errors name the shape, which people can find.
        let ill_formed = |property: &str, reason| Err(owner.ill_formed(property, reason));
        let mut about = owner.graph.about(node).iter();
        let other = about.find(|(name, _)| ![kind, v::PREFIXES].contains(&name.as_str()));
        if let Some((other, _)) = other {
            return ill_formed(other.as_str(), IllFormed::NoPart);
        }
        let mut texts = expression.all(kind);
        let (Some(text), None) = (texts.next(), texts.next()) else {
            return ill_formed(kind, IllFormed::SeveralValues);
        };
        let Some(text) = owner.typed(text, v::XSD_STRING) else {
            return ill_formed(kind, IllFormed::NotA("xsd:string"));
        };
        if expression.all(v::PREFIXES).nth(1).is_some() {
            return ill_formed(v::PREFIXES, IllFormed::SeveralValues);
        }
        let prefixes = self.prefixes.of(expression)?;
        let prefixes = prefixes.iter().map(|(name, iri)| (*name, iri));
        let options = ParseOptions::default();
        let query = match kind {
            v::SELECT => Query::read(text, &options, prefixes, prebound),
            _ => Query::read_expression(text, &options, prefixes, prebound),
        };
        let query = query.map_err(|error| {
            let problem = ShapeProblem::Constraint(Box::new(error));
            owner.error(kind, problem)
        })?;
        // The values that shapes calculate are not in the graph that it reads.
        let mut calculated = None;
        query.visit_properties(&mut |property| {
            if calculated.is_none() && derived.contains(property.as_str()) {
                calculated = Some(property.clone());
            }
        });
        if let Some(property) = calculated {
            return Err(owner.error(kind, ShapeProblem::ReadsCalculated(property)));
        }
        match query.columns().map(Iterator::count) {
            Some(1) => Ok(Some(query)),
            _ => ill_formed(kind, IllFormed::OneVariable),
        }
    }
    /// A value of `sh:sparql`. `None` if it is deactivated.
    fn constraint(
        &self,
        owner: &Owner<'_, 'g>,
        id: &'g Term,
    ) -> Result<Option<QueryConstraint>, ShapeError> {
        if !matches!(id, Term::Iri(_) | Term::BlankNode(_)) {
            return Err(owner.values.ill_formed(v::SPARQL, IllFormed::NoNode));
        }
        let values = Values {
            id,
            role: Role::Constraint,
            ..owner.values
        };
        let declared = Declared::by(v::SPARQL, id, ());
        let annotation = owner.annotations.about(owner.values, &declared)?;
        let switch = match values.switch()? {
            Switch::Off => return Ok(None),
            Switch::On => None,
            Switch::Given(expression) => Some(expression.clone()),
        };
        let Some(annotation) = annotation else {
            return Ok(None);
        };
        let severity = values.one(v::SEVERITY)?;
        let severity = severity.map(|severity| values.severity(severity));
        let messages = values.messages(values.all(v::MESSAGE))?;
        let prebound = Prebound {
            columns: vec![Variable::new("this".to_owned())],
            constants: Vec::new(),
            unbound: Vec::new(),
            path: owner.path_variable(),
        };
        Ok(Some(QueryConstraint {
            component: Iri::parse_owned(v::SPARQL_COMPONENT.to_owned())
                .expect("the vocabulary has only IRIs"),
            source: Some(id.clone()),
            body: QueryBody::Solutions(self.query(values, QueryKind::Solutions, &prebound)?),
            prebound,
            severity: severity.transpose()?.or(annotation.severity),
            messages: Self::first_of([messages, annotation.messages]),
            switches: switch.into_iter().chain(annotation.switch).collect(),
        }))
    }
    /// Each constraint that a shape has by the parameters of a component.
    fn uses(
        &self,
        owner: &Owner<'_, 'g>,
        component: &CustomComponent<'g>,
        found: &mut Queries,
    ) -> Result<(), ShapeError> {
        let mut ignore = |reason| {
            found.ignored.push(Ignored {
                shape: owner.values.id.clone(),
                component: component.iri.clone(),
                reason,
            });
        };
        let is_missing = |path: &Iri<String>| owner.values.all(path.as_str()).next().is_none();
        let mut parameters = component.parameters.iter();
        let missing = parameters.find(|one| !one.is_optional && is_missing(one.path));
        if let Some(missing) = missing {
            ignore(IgnoredReason::Incomplete(missing.path.clone()));
            return Ok(());
        }
        let Some((validator, kind)) = component.validator(owner.path.is_some()) else {
            ignore(IgnoredReason::NoValidator);
            return Ok(());
        };
        found.without_annotations(owner.values, validator.id);
        if let [only] = &component.parameters[..] {
            // Each value of the only parameter is a constraint.
            for value in owner.values.all(only.path.as_str()) {
                let declared = Declared::by(only.path.as_str(), value, ());
                if let Some(annotation) = owner.annotations.about(owner.values, &declared)? {
                    let constants = vec![(only.variable.clone(), value.clone())];
                    let given = Given {
                        constants,
                        unbound: Vec::new(),
                        annotation,
                    };
                    let used = self.used(owner, component, (validator, kind), given)?;
                    found.constraints.push(used);
                }
            }
            return Ok(());
        }
        // bounded: by the parameters of the component, as is the other one.
        let (mut constants, mut unbound) = (Vec::new(), Vec::new());
        let mut declared: Option<Declared<'g, ()>> = None;
        for parameter in &component.parameters {
            let path = parameter.path.as_str();
            let Some(value) = owner.values.one(path)? else {
                unbound.push(parameter.variable.clone());
                continue;
            };
            constants.push((parameter.variable.clone(), value.clone()));
            declared = Some(match declared {
                Some(declared) => declared.with(path),
                None => Declared::once(path, ()),
            });
        }
        let Some(declared) = declared else {
            return Ok(());
        };
        if let Some(annotation) = owner.annotations.about(owner.values, &declared)? {
            let given = Given {
                constants,
                unbound,
                annotation,
            };
            let used = self.used(owner, component, (validator, kind), given)?;
            found.constraints.push(used);
        }
        Ok(())
    }
    fn used(
        &self,
        owner: &Owner<'_, 'g>,
        component: &CustomComponent<'g>,
        (validator, kind): (Values<'g>, QueryKind),
        given: Given,
    ) -> Result<QueryConstraint, ShapeError> {
        let names: &[&str] = match kind {
            QueryKind::Solutions => &["this"],
            _ => &["this", "value"],
        };
        let columns = names.iter().map(|name| Variable::new((*name).to_owned()));
        let prebound = Prebound {
            columns: columns.collect(),
            constants: given.constants,
            unbound: given.unbound,
            path: match kind {
                QueryKind::Solutions => owner.path_variable(),
                _ => PathVariable::Ordinary,
            },
        };
        let messages = |values: Values<'g>| values.messages(values.all(v::MESSAGE));
        let query = self.query(validator, kind, &prebound)?;
        Ok(QueryConstraint {
            component: component.iri.clone(),
            source: None,
            body: match kind {
                QueryKind::Solutions => QueryBody::Solutions(query),
                _ => QueryBody::Values(query),
            },
            prebound,
            severity: given.annotation.severity,
            messages: Self::first_of([
                given.annotation.messages,
                messages(validator)?,
                messages(component.values)?,
            ]),
            switches: given.annotation.switch.into_iter().collect(),
        })
    }
    /// The first ones of which there are some.
    fn first_of<const N: usize>(messages: [Vec<Literal>; N]) -> Vec<MessageTemplate> {
        let mut messages = messages.into_iter().filter(|messages| !messages.is_empty());
        let messages = messages.next().into_iter().flatten();
        messages.map(MessageTemplate::new).collect()
    }
    fn query(
        &self,
        values: Values<'g>,
        kind: QueryKind,
        prebound: &Prebound,
    ) -> Result<Query, ShapeError> {
        let property = match kind {
            QueryKind::Solutions => v::SELECT,
            _ => v::ASK,
        };
        let text = values.string(property)?;
        let text = text.ok_or_else(|| values.ill_formed(property, IllFormed::Missing))?;
        let prefixes = self.prefixes.of(values)?;
        let prefixes = prefixes.iter().map(|(name, iri)| (*name, iri));
        let query = Query::read(text, &ParseOptions::default(), prefixes, prebound);
        let query = query.map_err(|error| {
            let problem = ShapeProblem::Constraint(Box::new(error));
            values.error(property, problem)
        })?;
        match (&query.form, kind) {
            (QueryForm::Ask, QueryKind::Values) => Ok(query),
            (QueryForm::Select, QueryKind::Solutions) => {
                // `SELECT *` has it if the pattern does, which the evaluation knows.
                let has_focus_node = query
                    .columns()
                    .is_none_or(|mut columns| columns.any(|column| column.name() == "this"));
                has_focus_node
                    .then_some(query)
                    .ok_or_else(|| values.ill_formed(property, IllFormed::NoFocusNode))
            }
            _ => Err(values.ill_formed(property, IllFormed::QueryForm)),
        }
    }
}
/// What a shape has for the parameters of a component.
struct Given {
    // bounded: by the parameters, as is the other one.
    constants: Vec<(Variable, Term)>,
    unbound: Vec<Variable>,
    annotation: Annotation,
}
impl Owner<'_, '_> {
    fn path_variable(&self) -> PathVariable {
        self.path.map_or(PathVariable::Predicate, |path| {
            PathVariable::Path(Path::from(path))
        })
    }
}
