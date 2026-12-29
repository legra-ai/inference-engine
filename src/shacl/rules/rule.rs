//! One rule, and the rules of SPARQL RL that it stands for.
use super::{
    checks::Checks, evaluated::RuleQuery, place::Place, template::Arguments,
    translation::Translation, triple::TripleRule,
};
use crate::shacl::{
    IllFormed, OrderedValue, ShapeError, ShapeProblem, ShapesGraph,
    discovery::Kinds,
    error::Role,
    expression::ExpressionReader,
    functions::{Known, Scope},
    prefixes::Declarations,
    values::Values,
    vocabulary as v,
};
use crate::sparql_rl::{
    Conforming, ConstructError, ConstructQuery, Element, Origin, PredicatePattern, Rule, RuleFocus,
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
    pub known: Known<'g>,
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
    /// The number of what its target nodes have to conform to. For a query that the store
    /// evaluates, that of its target nodes.
    pub condition: Option<usize>,
}
/// What a rule does.
enum Body {
    Query(ConstructQuery),
    /// The store evaluates it.
    Evaluated(Box<RuleQuery>),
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
    /// `None` if the rule is deactivated. The store evaluates a query that becomes no other
    /// rules, unless another processor orders them.
    pub fn rule(
        &self,
        id: &'g Term,
        is_ordered: bool,
    ) -> Result<Option<ShapeRule<'g>>, ShapeError> {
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
        let expected = expected.collect::<Result<Vec<_>, _>>()?;
        let runs_once = runs_once.transpose()?.unwrap_or(false);
        let of = |body| ShapeRule {
            values,
            layer: layer.clone(),
            order: order.clone(),
            runs_once,
            expected: expected.clone(),
            body,
            places: places.clone(),
            owners: owners.clone(),
            condition: None,
        };
        let rule = self.body(values).map(of);
        if is_ordered || self.kinds.triple_rules.has(id) {
            return rule.map(Some);
        }
        let checked = rule.and_then(|rule| rule.check(&self.known, self.limits).map(|()| rule));
        let has_focus_node = !places.contains(&Place::Global);
        match checked {
            Err(error) if matches!(error.problem(), ShapeProblem::Query(_)) => {
                // Its error is the better one, as it knows all of SPARQL.
                let query = self.evaluated(values, has_focus_node)?;
                let query = query.map(|query| Body::Evaluated(Box::new(query)));
                query.map(|query| Some(of(query))).ok_or(error)
            }
            #[cfg(test)]
            Ok(rule) if self.graph.evaluates_all => {
                let query = self.evaluated(values, has_focus_node).ok().flatten();
                let query = query.map(|query| Body::Evaluated(Box::new(query)));
                Ok(Some(query.map_or(rule, of)))
            }
            checked => checked.map(Some),
        }
    }
    /// The query of a rule for the store. `None` if it has another form.
    fn evaluated(
        &self,
        rule: Values<'g>,
        has_focus_node: bool,
    ) -> Result<Option<RuleQuery>, ShapeError> {
        let (owner, arguments) = match self.kinds.sparql_rules.has(rule.id) {
            true => (rule, Arguments::default()),
            false => self.arguments(rule)?,
        };
        RuleQuery::read(owner, &self.prefixes, &arguments, has_focus_node)
    }
    fn body(&self, rule: Values<'g>) -> Result<Body, ShapeError> {
        let is_query = self.kinds.sparql_rules.has(rule.id);
        if self.kinds.triple_rules.has(rule.id) {
            if is_query {
                return Err(rule.error(v::CONSTRUCT, ShapeProblem::Unsupported));
            }
            let reader = ExpressionReader {
                owner: rule,
                known: &self.known,
                scope: Scope::FocusNode,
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
        let (template, arguments) = self.arguments(rule)?;
        let mut query = self.construct(template)?;
        for (variable, value) in &arguments.values {
            let bound = query.bind(variable, value);
            query = bound.map_err(|error| Self::refused(template, error))?;
        }
        Ok(query.without_values(&arguments.missing))
    }
    /// The template of a rule, and the values for its parameters.
    fn arguments(&self, rule: Values<'g>) -> Result<(Values<'g>, Arguments), ShapeError> {
        for class in rule.all(v::TYPE) {
            let Some(template) = self.template(class) else {
                continue;
            };
            let declared = self.kinds.rules.has_class(template.id);
            if !declared {
                return Err(template.ill_formed(v::SUBCLASS, IllFormed::NoRuleClass));
            }
            return Ok((template, Arguments::of(rule, template)?));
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
    /// Whether its query becomes rules that can run.
    fn check(&self, known: &Known<'_>, limits: &RuleLimits) -> Result<(), ShapeError> {
        for (rule, focus) in self.rules(None, known, limits, &mut Checks::default())? {
            let program = rule.compile(0, &Origin { owner: 0, focus }, limits);
            program.map_err(|error| RuleReader::refused(self.values, error))?;
        }
        Ok(())
    }
    /// The query that the store evaluates, if there is one and it has something to run for.
    pub fn evaluated(&self) -> Option<&RuleQuery> {
        match &self.body {
            Body::Evaluated(query) if !self.places.is_empty() => Some(query),
            _ => None,
        }
    }
    /// The property for an error about the whole rule.
    pub const fn main_property(&self) -> &'static str {
        match self.body {
            Body::Query(_) | Body::Evaluated(_) => v::CONSTRUCT,
            Body::Triple(_) => v::OBJECT,
        }
    }
    pub const fn is_query(&self) -> bool {
        !matches!(self.body, Body::Triple(_))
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
    /// The rules that its query becomes, if the store evaluates it as the one with a number.
    pub fn rules_of_query(&self, number: usize) -> Vec<Rule> {
        let query = self.evaluated().into_iter();
        query
            .flat_map(|query| query.rules(number, self.name().as_ref()))
            .collect()
    }
    /// The rules and what each runs for, with the subclasses that `below` gives written out.
    pub fn rules(
        &self,
        below: Option<&Subclasses<'_>>,
        known: &Known<'_>,
        limits: &RuleLimits,
        checks: &mut Checks,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let mut rules = self.rules_for_all(below, known, limits, checks)?;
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
        known: &Known<'_>,
        limits: &RuleLimits,
        checks: &mut Checks,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let body = match &self.body {
            Body::Query(query) => query,
            Body::Evaluated(_) => return Ok(Vec::new()),
            Body::Triple(triple) => {
                let mut rules = Vec::new();
                for place in &self.places {
                    let mut translation = Translation::new(self.values, place, known, limits);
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
