//! One rule, and the rules of SPARQL RL that it stands for.
use super::{
    checks::Checks, place::Place, prefixes::Declarations, template::Arguments,
    translation::Translation, triple::TripleRule,
};
use crate::shacl::{
    IllFormed, OrderedValue, ShapeError, ShapeProblem, ShapesGraph, discovery::Kinds, error::Role,
    expression::ExpressionReader, values::Values, vocabulary as v,
};
use crate::sparql_rl::{
    Conforming, ConstructError, ConstructQuery, Element, PredicatePattern, Rule, RuleFocus,
    RuleLimits, Target, TermPattern, TriplePattern, UnsupportedSparql,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::HashSet;

/// Reads the rules of one graph.
pub(super) struct RuleReader<'g> {
    pub graph: &'g ShapesGraph,
    pub kinds: Kinds<'g>,
    pub prefixes: Declarations<'g>,
    pub limits: &'g RuleLimits,
    /// Properties that shapes calculate.
    // bounded: by the statements of the shapes graph.
    pub derived: HashSet<&'g str>,
}
/// Gives a class and all below it.
type Subclasses<'a> = dyn Fn(&Iri<String>) -> Vec<Iri<String>> + 'a;
/// A rule that is not deactivated.
pub(super) struct ShapeRule<'g> {
    pub values: Values<'g>,
    /// The number of its layer, if it has one.
    pub layer: Option<OrderedValue>,
    /// The number of its place in the layer, if it has one.
    pub order: Option<OrderedValue>,
    pub runs_once: bool,
    /// Properties whose calculated values it reads.
    // bounded: by the statements of the shapes graph.
    pub expected: Vec<Iri<String>>,
    body: Body,
    // bounded: by the statements of the shapes graph.
    places: Vec<Place>,
    /// The shapes that have it and are not deactivated.
    pub owners: Vec<Values<'g>>,
    /// The number of what its target nodes have to conform to.
    pub condition: Option<usize>,
}
/// What a rule does.
enum Body {
    Query(ConstructQuery),
    Triple(Box<TripleRule>),
}
impl<'g> RuleReader<'g> {
    /// The properties for which a shape calculates values.
    pub fn derived(graph: &'g ShapesGraph) -> HashSet<&'g str> {
        let has_values = |shape: &&Term| {
            let mut properties = v::DERIVED.into_iter();
            properties.any(|property| graph.objects(shape, property).next().is_some())
        };
        let shapes = graph.subjects().filter(has_values);
        let paths = shapes.flat_map(|shape| graph.objects(shape, v::PATH));
        let paths = paths.filter_map(|path| match path {
            Term::Iri(iri) => Some(iri.as_str()),
            _ => None,
        });
        paths.collect()
    }
    const fn rule_values(&self, id: &'g Term) -> Values<'g> {
        Values {
            graph: self.graph,
            id,
            role: Role::Rule,
        }
    }
    /// `None` if the rule is deactivated.
    pub fn rule(&self, id: &'g Term) -> Result<Option<ShapeRule<'g>>, ShapeError> {
        let values = self.rule_values(id);
        if values.deactivated()? {
            return Ok(None);
        }
        if values.all(v::PROCESSOR).next().is_some() {
            return Err(values.error(v::PROCESSOR, ShapeProblem::Processor));
        }
        let expected = values.all(v::EXPECTED);
        let expected = expected.map(|property| values.iri(v::EXPECTED, property));
        let layer = values.number(v::LAYER)?;
        let order = values.number(v::ORDER)?;
        let once = values.one(v::RUN_ONCE)?;
        let runs_once = once.map(|once| values.boolean(v::RUN_ONCE, once));
        let (places, owners) = self.places(values)?;
        Ok(Some(ShapeRule {
            values,
            layer,
            order,
            runs_once: runs_once.transpose()?.unwrap_or(false),
            expected: expected.collect::<Result<_, _>>()?,
            body: self.body(values)?,
            places,
            owners,
            condition: None,
        }))
    }
    fn body(&self, rule: Values<'g>) -> Result<Body, ShapeError> {
        let is_query = self.kinds.sparql_rules.has(rule.id);
        if self.kinds.triple_rules.has(rule.id) {
            if is_query {
                return Err(rule.error(v::CONSTRUCT, ShapeProblem::Unsupported));
            }
            let reader = ExpressionReader {
                owner: rule,
                derived: &self.derived,
            };
            return TripleRule::read(reader).map(|rule| Body::Triple(Box::new(rule)));
        }
        let query = match is_query {
            true => self.construct(rule),
            false => self.template_query(rule),
        };
        query.map(Body::Query)
    }
    /// The query of a template, with the values of its parameters.
    fn template_query(&self, rule: Values<'g>) -> Result<ConstructQuery, ShapeError> {
        for class in rule.all(v::TYPE) {
            let Some(template) = self.template(class) else {
                continue;
            };
            let declared = self.kinds.rules.has_class(template.id);
            if !declared {
                return Err(template.ill_formed(v::SUBCLASS, IllFormed::NoRuleClass));
            }
            let arguments = Arguments::of(rule, template)?;
            let mut query = self.construct(template)?;
            for (variable, value) in &arguments.values {
                let bound = query.bind(variable, value);
                query = bound.map_err(|error| Self::refused(template, error))?;
            }
            return Ok(query.without_values(&arguments.missing));
        }
        Err(rule.error(v::TYPE, ShapeProblem::RuleType))
    }
    /// The template that a class is, or the first one above it.
    fn template(&self, class: &'g Term) -> Option<Values<'g>> {
        let found = self.kinds.above(self.graph, class);
        let id = found
            .into_iter()
            .find(|class| self.kinds.templates.has(class))?;
        Some(Values {
            graph: self.graph,
            id,
            role: Role::Template,
        })
    }
    fn construct(&self, owner: Values<'g>) -> Result<ConstructQuery, ShapeError> {
        owner.required(v::CONSTRUCT)?;
        let text = owner.string(v::CONSTRUCT)?.unwrap_or_default();
        let prefixes = self.prefixes.of(owner)?;
        let prefixes = prefixes.iter().map(|(prefix, iri)| (*prefix, iri));
        ConstructQuery::parse(text, prefixes, self.limits)
            .map_err(|error| Self::refused(owner, error))
    }
    fn refused(owner: Values<'_>, error: ConstructError) -> ShapeError {
        owner.error(v::CONSTRUCT, ShapeProblem::Query(Box::new(error)))
    }
    /// What a rule is for: the targets of all shapes that have it, without repetition, and
    /// these shapes.
    fn places(&self, rule: Values<'g>) -> Result<(Vec<Place>, Vec<Values<'g>>), ShapeError> {
        // bounded: by the statements of the shapes graph, as is the other one.
        let mut places = Vec::new();
        let mut owners = Vec::new();
        let mut has_shape = false;
        for shape in self.graph.subjects() {
            if !self.graph.objects(shape, v::RULE).any(|id| id == rule.id) {
                continue;
            }
            has_shape = true;
            let shape = Values {
                graph: self.graph,
                id: shape,
                role: Role::Shape,
            };
            if shape.deactivated()? {
                continue;
            }
            for property in v::OTHER_TARGETS {
                if shape.all(property).next().is_some() {
                    return Err(shape.error(property, ShapeProblem::Unsupported));
                }
            }
            owners.push(shape);
            let targets = self.kinds.targets(shape)?;
            let targets = targets.into_iter().map(Place::of);
            let by_name = match shape.id {
                Term::Iri(iri) => Some(Place::naming(iri)),
                _ => None,
            };
            for place in targets.chain(by_name) {
                if !places.contains(&place) {
                    places.push(place);
                }
            }
        }
        if !has_shape {
            places.push(Place::Global);
        }
        Ok((places, owners))
    }
}
impl ShapeRule<'_> {
    /// The property for an error about the whole rule.
    pub const fn main_property(&self) -> &'static str {
        match self.body {
            Body::Query(_) => v::CONSTRUCT,
            Body::Triple(_) => v::OBJECT,
        }
    }
    pub const fn is_query(&self) -> bool {
        matches!(self.body, Body::Query(_))
    }
    /// How many rules it stands for at most, with this many subclasses of its classes. A
    /// triple rule can stand for more, as it says itself.
    pub fn width(&self, below: impl Fn(&Iri<String>) -> usize) -> usize {
        let widths = self.places.iter().map(|place| match place {
            Place::Pattern(target) => target.class.as_ref().map_or(1, &below),
            _ => 1,
        });
        widths.sum()
    }
    /// The rules and what each runs for, with the subclasses that `below` gives written out.
    pub fn rules(
        &self,
        below: Option<&Subclasses<'_>>,
        limits: &RuleLimits,
        checks: &mut Checks,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let mut rules = self.rules_for_all(below, limits, checks)?;
        if let Some(condition) = self.condition {
            for (rule, focus) in &mut rules {
                let node = match focus {
                    RuleFocus::Graph => continue,
                    RuleFocus::Node(node) => node.term(),
                    RuleFocus::Target => TermPattern::Variable(Target::node()),
                };
                let first = usize::from(matches!(focus, RuleFocus::Target));
                let conforming = Element::Conforming(Conforming { node, condition });
                rule.body.insert(first, conforming.here());
            }
        }
        Ok(rules)
    }
    /// The same, whatever a node has to conform to.
    fn rules_for_all(
        &self,
        below: Option<&Subclasses<'_>>,
        limits: &RuleLimits,
        checks: &mut Checks,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let body = match &self.body {
            Body::Query(query) => query,
            Body::Triple(triple) => {
                let mut rules = Vec::new();
                for place in &self.places {
                    let mut translation = Translation::new(self.values, place, limits);
                    rules.extend(triple.rules(&mut translation, self.name().as_ref())?);
                    rules.extend(translation.checks(checks)?);
                }
                return Ok(rules);
            }
        };
        let refused = |error| RuleReader::refused(self.values, error);
        // bounded: the places of the rule, with the subclasses of the shapes graph.
        let mut rules = Vec::new();
        for place in &self.places {
            let mut query = body.clone();
            let (target, focus) = match place {
                Place::Global => (None, RuleFocus::Graph),
                Place::Node(node) => {
                    let bound = query.bind(&Target::node(), node);
                    query = bound.map_err(refused)?;
                    (None, RuleFocus::Node(node.clone()))
                }
                Place::Pattern(target) => match (&target.class, below) {
                    (Some(class), Some(below)) => {
                        for class in below(class) {
                            let target = Place::instances(TermPattern::Iri(class), None);
                            let name = self.name();
                            let one = query.clone().into_rules(name.as_ref(), Some(&target));
                            let one = one.map_err(refused)?.into_iter();
                            rules.extend(one.map(|rule| (rule, RuleFocus::Target)));
                        }
                        continue;
                    }
                    _ => (Some(target.as_ref().clone()), RuleFocus::Target),
                },
            };
            let one = query.into_rules(self.name().as_ref(), target.as_ref());
            let one = one.map_err(refused)?.into_iter();
            rules.extend(one.map(|rule| (rule, focus.clone())));
        }
        // The language of these rules has no temporary facts, so its engines would keep them.
        for (rule, _) in rules.iter().filter(|_| below.is_some()) {
            let is_temporary = |triple: &TriplePattern| matches!(&triple.predicate, PredicatePattern::Iri(iri) if iri.as_str() == v::TEMPORARY);
            if rule.head.iter().any(is_temporary) {
                return Err(refused(ConstructError::Unsupported {
                    position: rule.position,
                    part: UnsupportedSparql::Temporary,
                }));
            }
        }
        Ok(rules)
    }
    /// A name for messages, if the rule becomes a single one.
    fn name(&self) -> Option<Iri<String>> {
        match self.values.id {
            Term::Iri(iri) => Some(iri.clone()),
            _ => None,
        }
    }
}
