//! The values that property shapes calculate, as rules for the step before a layer.
use super::{
    checks::Checks, choice::Choice, place::Place, rule::RuleReader, translation::Translation,
};
use crate::shacl::{
    ShapeError, ShapeProblem,
    error::Role,
    expression::{Expression, ExpressionReader},
    functions::Scope,
    operation::Operation,
    values::Values,
    vocabulary as v,
};
use crate::sparql_rl::{
    BuiltInFunction, Element, PredicatePattern, Rule, RuleElement, RuleFocus, TermPattern,
    TriplePattern,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{ExpressionForm, ShaclPath};
use std::collections::HashSet;

/// A shape whose nodes are focus nodes of another one.
struct Parent<'g> {
    shape: Values<'g>,
    /// Where these nodes are, seen from its own focus nodes. `None` if it has no path.
    path: Option<ShaclPath>,
}
/// The way from the target of a shape to focus nodes of a shape inside it.
#[derive(Clone)]
struct Way {
    place: Place,
    // bounded: by the statements of the shapes graph.
    paths: Vec<ShaclPath>,
}
/// The rules for the values that one shape calculates.
pub(super) struct DerivedShape<'g> {
    pub owner: Values<'g>,
    // bounded: `RuleLimits::rules`.
    pub rules: Vec<(Rule, RuleFocus)>,
}
/// Reads the shapes that calculate values of the properties that rules expect.
pub(super) struct DerivedReader<'r, 'g> {
    pub rules: &'r RuleReader<'g>,
}
impl<'g> DerivedReader<'_, 'g> {
    fn values(&self, shape: &'g Term) -> Values<'g> {
        Values {
            graph: self.rules.graph,
            id: shape,
            role: Role::Shape,
        }
    }
    /// The rules for all calculated values of some properties, each shape apart.
    pub fn read(
        &self,
        expected: &HashSet<&Iri<String>>,
        checks: &mut Checks,
    ) -> Result<Vec<DerivedShape<'g>>, ShapeError> {
        // bounded: `RuleLimits::rules` for each shape.
        let mut all = Vec::new();
        for shape in self.rules.graph.subjects() {
            let shape = self.values(shape);
            let has_some = |property| shape.all(property).next().is_some();
            if !v::DERIVED.into_iter().any(has_some) {
                continue;
            }
            let mut paths = shape.all(v::PATH).filter_map(|path| match path {
                Term::Iri(path) => Some(path),
                _ => None,
            });
            let Some(path) = paths.find(|path| expected.contains(path)) else {
                continue;
            };
            if shape.deactivated()? {
                continue;
            }
            // It can have only one.
            shape.one(v::PATH)?;
            all.push(DerivedShape {
                owner: shape,
                rules: self.shape(shape, path, checks)?,
            });
        }
        Ok(all)
    }
    fn shape(
        &self,
        shape: Values<'g>,
        path: &Iri<String>,
        checks: &mut Checks,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let reader = ExpressionReader {
            owner: shape,
            known: &self.rules.known,
            scope: Scope::FocusNode,
        };
        let [values, default] = v::DERIVED.map(|property| reader.value(property));
        let (values, default) = (values?, default?);
        let ways = self.ways(shape, &mut Vec::new())?;
        if ways.iter().any(|way| !way.paths.is_empty()) {
            for (property, expression) in v::DERIVED.into_iter().zip([&values, &default]) {
                // The way to a node would decide how many new terms it gets.
                if expression.as_ref().is_some_and(|one| self.makes_terms(one)) {
                    return Err(shape.error(property, ShapeProblem::Unsupported));
                }
            }
        }
        // bounded: `RuleLimits::rules`.
        let mut rules = Vec::new();
        for way in &ways {
            for mut translation in self.translations(shape, way)? {
                let head = |evaluation: &Translation<'_, '_>, node: &TermPattern| {
                    let subject = evaluation.evaluation.focus()?;
                    let path = TermPattern::Iri(path.clone());
                    Ok::<_, ShapeError>(TriplePattern::of([&subject, &path, node]))
                };
                let calculated = match &values {
                    Some(values) => translation.evaluation.nodes(values)?,
                    None => Vec::new(),
                };
                for choice in &calculated {
                    if let Some(head) = head(&translation, &choice.node)? {
                        rules.push(translation.rule(None, head, [&choice.elements])?);
                    }
                }
                let is_always_there = |choice: &Choice| choice.presence().is_empty();
                if let Some(default) = &default
                    && !calculated.iter().any(is_always_there)
                {
                    let before = translation.evaluation.checks.len();
                    let defaults = translation.evaluation.nodes(default)?;
                    let missing = self.missing(&mut translation, path, &calculated)?;
                    let conditions = std::slice::from_ref(&missing);
                    translation.evaluation.only_under(conditions, before)?;
                    for choice in &defaults {
                        if let Some(head) = head(&translation, &choice.node)? {
                            let parts = [&missing, &choice.elements];
                            rules.push(translation.rule(None, head, parts)?);
                        }
                    }
                }
                rules.extend(translation.checks(checks)?);
                if rules.len() > self.rules.limits.rules() {
                    let problem = ShapeProblem::TooManyRules(self.rules.limits.rules());
                    return Err(shape.error(v::PATH, problem));
                }
            }
        }
        Ok(rules)
    }
    /// What matches if a focus node has no value of its own and none that `sh:values` gives.
    fn missing(
        &self,
        translation: &mut Translation<'_, '_>,
        path: &Iri<String>,
        calculated: &[Choice],
    ) -> Result<Vec<RuleElement>, ShapeError> {
        let evaluation = &mut translation.evaluation;
        let mut missing = evaluation.none_of(v::DERIVED[1], calculated)?;
        let any = TermPattern::Variable(evaluation.fresh());
        let subject = evaluation.focus()?;
        // Anything else is the subject of nothing.
        if matches!(subject, TermPattern::Iri(_) | TermPattern::Variable(_)) {
            let value = Element::Triple(TriplePattern {
                subject,
                predicate: PredicatePattern::Iri(path.clone()),
                object: any,
            });
            missing.push(Element::absence(vec![value.here()]).here());
        }
        Ok(missing)
    }
    fn makes_terms(&self, expression: &Expression) -> bool {
        type Form = ExpressionForm<Term>;
        let any = |parts: &[Box<Expression>]| parts.iter().any(|part| self.makes_terms(part));
        match expression.form() {
            Form::Sparql {
                function,
                arguments,
            } => {
                let new = [
                    BuiltInFunction::BNode,
                    BuiltInFunction::Uuid,
                    BuiltInFunction::StrUuid,
                ];
                let operation = Operation::of(*function);
                let makes = matches!(operation, Some(Operation::Call(one)) if new.contains(&one));
                makes || any(arguments)
            }
            Form::CustomList {
                function,
                arguments,
            } => any(arguments) || self.makes_terms(self.rules.known.body(function)),
            Form::Concat(members) => any(members),
            Form::Distinct(inner) => self.makes_terms(inner),
            Form::If { branches, .. } => {
                let mut branches = branches.then().into_iter().chain(branches.otherwise());
                branches.any(|branch| self.makes_terms(branch))
            }
            _ => false,
        }
    }
    /// One translation for each sequence of properties that a way can take.
    fn translations(
        &self,
        shape: Values<'g>,
        way: &Way,
    ) -> Result<Vec<Translation<'_, 'g>>, ShapeError> {
        let start = || Translation::new(shape, &way.place, &self.rules.known, self.rules.limits);
        // bounded: `RuleLimits::rules`.
        let mut all = vec![start()];
        for path in &way.paths {
            let mut longer = Vec::new();
            for translation in all {
                let names = translation.evaluation.names;
                let ways = translation.evaluation.ways(path, false)?;
                let count = longer.len() + ways.len();
                translation.evaluation.refuse_too_many(count)?;
                for steps in ways {
                    let mut next = start();
                    next.evaluation.names = names;
                    let node = Choice {
                        elements: translation.start.clone(),
                        node: translation.evaluation.focus()?,
                    };
                    if let Some(end) = next.evaluation.walk(node, &steps)? {
                        next.start = end.elements;
                        next.evaluation.focus = Some(end.node);
                        longer.push(next);
                    }
                }
            }
            all = longer;
        }
        Ok(all)
    }
    /// Every way to focus nodes of a shape: its own targets, and those of the shapes around it.
    /// `inside` are the shapes that this one is a part of the search for.
    fn ways(&self, shape: Values<'g>, inside: &mut Vec<&'g Term>) -> Result<Vec<Way>, ShapeError> {
        if inside.contains(&shape.id) {
            return Err(shape.error(v::PROPERTY, ShapeProblem::Recursive));
        }
        for property in v::OTHER_TARGETS {
            if shape.all(property).next().is_some() {
                return Err(shape.error(property, ShapeProblem::Unsupported));
            }
        }
        let targets = self.rules.kinds.targets(shape)?;
        let by_name = match shape.id {
            Term::Iri(iri) => Some(Place::naming(iri)),
            _ => None,
        };
        let places = targets.into_iter().map(Place::of).chain(by_name);
        let own = places.map(|place| Way {
            place,
            paths: Vec::new(),
        });
        // bounded: `RuleLimits::rules`.
        let mut ways: Vec<_> = own.collect();
        inside.push(shape.id);
        for parent in self.parents(shape)? {
            for mut way in self.ways(parent.shape, inside)? {
                way.paths.extend(parent.path.clone());
                ways.push(way);
            }
            if ways.len() > self.rules.limits.rules() {
                let problem = ShapeProblem::TooManyRules(self.rules.limits.rules());
                return Err(shape.error(v::PATH, problem));
            }
        }
        inside.pop();
        Ok(ways)
    }
    /// The shapes that use a shape for their own nodes, but for deactivated ones.
    fn parents(&self, shape: Values<'g>) -> Result<Vec<Parent<'g>>, ShapeError> {
        // bounded: by the statements of the shapes graph.
        let mut parents = Vec::new();
        for id in self.rules.graph.subjects() {
            let parent = self.values(id);
            let has_nodes_for_it = self.rules.graph.referred_by(id).contains(&shape.id);
            // Other uses, of which it is not known here what the focus nodes are.
            let mut about = self
                .rules
                .graph
                .about(id)
                .iter()
                .filter(|(_, value)| value == shape.id);
            let other = about.find_map(|(property, _)| {
                let property = property.as_str();
                let is_use = match v::local(property) {
                    // The first ones are about a node, and not a shape for one.
                    Some("shape" | "targetNode" | "targetClass" | "hasValue") => false,
                    Some("property" | "node" | "not" | "qualifiedValueShape") => false,
                    Some(_) => true,
                    None => property.starts_with(v::EXPRESSIONS),
                };
                is_use.then_some(property)
            });
            if !has_nodes_for_it && other.is_none() || parent.deactivated()? {
                continue;
            }
            // The values that it calculates itself are among its nodes, too.
            let calculates = v::DERIVED
                .into_iter()
                .find(|property| parent.all(property).next().is_some());
            if let Some(property) = calculates.or(other) {
                return Err(parent.error(property, ShapeProblem::Unsupported));
            }
            let path = parent.one(v::PATH)?;
            let path = path.map(|path| parent.property_path(v::PATH, path));
            parents.push(Parent {
                shape: parent,
                path: path.transpose()?,
            });
        }
        Ok(parents)
    }
}
