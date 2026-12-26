//! One rule, and the rules of SPARQL RL that it stands for.
use super::{prefixes::Declarations, template::Arguments};
use crate::shacl::{
    IllFormed, OrderedValue, ShapeError, ShapeProblem, ShapeTarget, ShapesGraph, discovery::Kinds,
    error::Role, values::Values, vocabulary as v,
};
use crate::sparql_rl::{
    BoundValue, ConstructError, ConstructQuery, PredicatePattern, Rule, RuleFocus, RuleLimits,
    Target, TermPattern, TriplePattern, UnsupportedSparql,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;

/// Reads the rules of one graph.
pub(super) struct RuleReader<'g> {
    pub graph: &'g ShapesGraph,
    pub kinds: Kinds<'g>,
    pub prefixes: Declarations<'g>,
    pub limits: &'g RuleLimits,
}
/// Gives a class and all below it.
type Subclasses<'a> = dyn Fn(&Iri<String>) -> Vec<Iri<String>> + 'a;
/// The nodes that a rule is for.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Place {
    /// All of the graph at once.
    Global,
    Node(BoundValue),
    Pattern(Box<Target>),
}
/// A rule that is not deactivated.
pub(super) struct ShapeRule<'g> {
    pub values: Values<'g>,
    /// The number of its layer, if it has one.
    pub layer: Option<OrderedValue>,
    /// The number of its place in the layer, if it has one.
    pub order: Option<OrderedValue>,
    pub runs_once: bool,
    query: ConstructQuery,
    // bounded: by the statements of the shapes graph.
    places: Vec<Place>,
}
impl<'g> RuleReader<'g> {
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
        for property in [v::CONDITION, v::EXPECTED] {
            if values.all(property).next().is_some() {
                return Err(values.error(property, ShapeProblem::Unsupported));
            }
        }
        let layer = values.number(v::LAYER)?;
        let order = values.number(v::ORDER)?;
        let once = values.one(v::RUN_ONCE)?;
        let runs_once = once.map(|once| values.boolean(v::RUN_ONCE, once));
        Ok(Some(ShapeRule {
            values,
            layer,
            order,
            runs_once: runs_once.transpose()?.unwrap_or(false),
            query: self.query(values)?,
            places: self.places(values)?,
        }))
    }
    /// The query of a rule, with the values of its parameters.
    fn query(&self, rule: Values<'g>) -> Result<ConstructQuery, ShapeError> {
        if self.kinds.sparql_rules.has(rule.id) {
            return self.construct(rule);
        }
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
        let is_triple_rule = rule.all(v::TYPE).any(|class| v::is(class, v::TRIPLE_RULE));
        Err(match is_triple_rule {
            true => rule.error(v::SUBJECT, ShapeProblem::Unsupported),
            false => rule.error(v::TYPE, ShapeProblem::RuleType),
        })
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
    /// What a rule is for: the targets of all shapes that have it, without repetition.
    fn places(&self, rule: Values<'g>) -> Result<Vec<Place>, ShapeError> {
        let mut places = Vec::new();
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
        Ok(places)
    }
}
impl ShapeRule<'_> {
    /// How many rules it stands for at most, with this many subclasses of its classes.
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
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let refused = |error| RuleReader::refused(self.values, error);
        // bounded: the places of the rule, with the subclasses of the shapes graph.
        let mut rules = Vec::new();
        for place in &self.places {
            let mut query = self.query.clone();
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
                            let rule = query.clone().into_rule(self.name(), Some(target));
                            rules.push((rule.map_err(refused)?, RuleFocus::Target));
                        }
                        continue;
                    }
                    _ => (Some(target.as_ref().clone()), RuleFocus::Target),
                },
            };
            let rule = query.into_rule(self.name(), target);
            rules.push((rule.map_err(refused)?, focus));
        }
        for (rule, _) in &rules {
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
impl Place {
    fn other() -> TermPattern {
        TermPattern::Variable(Target::way())
    }
    fn iri(text: &str) -> PredicatePattern {
        let iri = Iri::parse_owned(text.to_owned());
        PredicatePattern::Iri(iri.expect("the vocabulary has only IRIs"))
    }
    fn instances(object: TermPattern, class: Option<Iri<String>>) -> Target {
        let pattern = TriplePattern {
            subject: TermPattern::Variable(Target::node()),
            predicate: Self::iri(v::TYPE),
            object,
        };
        Target { pattern, class }
    }
    fn of(target: ShapeTarget) -> Self {
        let this = TermPattern::Variable(Target::node());
        let (subject, property, object) = match target {
            ShapeTarget::Node(Term::Iri(iri)) => return Self::Node(BoundValue::Iri(iri)),
            ShapeTarget::Node(Term::Literal(literal)) => {
                return Self::Node(BoundValue::Literal(literal));
            }
            ShapeTarget::Node(_) => unreachable!("the reader of targets refuses other nodes"),
            ShapeTarget::Class(class) => {
                return Self::Pattern(Box::new(Self::instances(Self::other(), Some(class))));
            }
            ShapeTarget::SubjectsOf(property) => (this, property, Self::other()),
            ShapeTarget::ObjectsOf(property) => (Self::other(), property, this),
        };
        Self::Pattern(Box::new(Target {
            pattern: TriplePattern {
                subject,
                predicate: PredicatePattern::Iri(property),
                object,
            },
            class: None,
        }))
    }
    /// The nodes that name the shape themselves.
    fn naming(shape: &Iri<String>) -> Self {
        Self::Pattern(Box::new(Target {
            pattern: TriplePattern {
                subject: TermPattern::Variable(Target::node()),
                predicate: Self::iri(v::SHAPE),
                object: TermPattern::Iri(shape.clone()),
            },
            class: None,
        }))
    }
}
