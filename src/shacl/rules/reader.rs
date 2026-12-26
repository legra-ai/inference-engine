//! From a shapes graph to programs.
use super::{
    InferenceRules, Purpose,
    prefixes::Declarations,
    rule::{RuleReader, ShapeRule},
    selection::{Selection, Selector},
};
use crate::{
    reasoning::{Layer, RuleProgram},
    shacl::{
        IllFormed, OrderedValue, ShapeError, ShapeName, ShapeProblem, ShapesGraph,
        conditions::ConditionsReader, discovery::Kinds, error::Role, values::Values,
        vocabulary as v,
    },
    sparql_rl::{ConstructError, Origin, Rule, RuleLimits, RuleSet},
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use std::cmp::Ordering;

pub(super) struct RulesReader<'g> {
    reader: RuleReader<'g>,
}
impl<'g> RulesReader<'g> {
    pub fn new(graph: &'g ShapesGraph, limits: &'g RuleLimits) -> Self {
        let kinds = Kinds::new(graph);
        Self {
            reader: RuleReader {
                graph,
                prefixes: Declarations::new(graph, &kinds),
                kinds,
                limits,
                derived: RuleReader::derived(graph),
            },
        }
    }
    pub fn read(self, purpose: Purpose) -> Result<Option<InferenceRules>, ShapeError> {
        let RuleReader { graph, kinds, .. } = &self.reader;
        let selection = Selector { graph, kinds }.select(purpose)?;
        // bounded: by the statements of the shapes graph.
        let mut rules = Vec::new();
        for id in &selection.rules {
            rules.extend(self.reader.rule(id)?);
        }
        if rules.is_empty() {
            return Ok(None);
        }
        let values = rules.iter().map(|rule: &ShapeRule<'_>| rule.values);
        let mut conditions = ConditionsReader::new(graph, kinds, values)?;
        for rule in &mut rules {
            rule.condition = conditions.number(rule.values, &rule.owners)?;
        }
        let (layers, names) = match selection.ordered_by {
            Some(set)
                if rules
                    .iter()
                    .any(|rule| selection.ordered.contains(rule.values.id)) =>
            {
                let (program, names) = self.in_order(set, &selection, &rules)?;
                (vec![Layer::Together(program)], names)
            }
            _ => (self.in_layers(&rules)?, Vec::new()),
        };
        Ok(Some(InferenceRules::new(
            graph,
            rules.len(),
            &layers,
            names,
            conditions.finish(),
        )))
    }
    /// The program of each layer.
    fn in_layers(&self, rules: &[ShapeRule<'g>]) -> Result<Vec<Layer<RuleProgram>>, ShapeError> {
        let limits = self.reader.limits;
        let mut layers = Vec::new();
        let mut index = 0;
        for layer in Self::numbered(rules.iter(), |rule| rule.layer.as_ref()) {
            // bounded: the rules of the shapes graph, as all lists here.
            let mut compiled = Vec::with_capacity(layer.len());
            let mut in_steps = false;
            for rule in layer {
                Self::refuse_more_than(limits.rules(), index + rule.width(|_| 1), rule)?;
                in_steps |= rule.runs_once;
                let owner = index;
                let mut programs = Vec::new();
                let rules = rule.rules(None, limits)?;
                Self::refuse_more_than(limits.rules(), index + rules.len(), rule)?;
                for (one, focus) in rules {
                    in_steps |= one.depends_on_order();
                    let program = one.compile(index, &Origin { owner, focus }, limits);
                    programs.push(program.map_err(|error| Self::query(rule, error))?);
                    index += 1;
                }
                compiled.push((rule, programs));
            }
            layers.push(match in_steps {
                true => {
                    let (once, repeated) =
                        compiled.into_iter().partition(|(rule, _)| rule.runs_once);
                    Layer::InSteps {
                        once: Self::steps(once),
                        repeated: Self::steps(repeated),
                    }
                }
                false => {
                    let programs = compiled.iter().flat_map(|(_, programs)| programs);
                    Layer::Together(programs.fold(RuleProgram::default(), |all, program| {
                        all.extended_by(program)
                    }))
                }
            });
        }
        Ok(layers)
    }
    /// One step for all rules with the same order.
    fn steps(rules: Vec<(&ShapeRule<'g>, Vec<RuleProgram>)>) -> Vec<RuleProgram> {
        let groups = Self::numbered(rules.into_iter(), |(rule, _)| rule.order.as_ref());
        let steps = groups.into_iter().map(|group| {
            let programs = group.into_iter().flat_map(|(_, programs)| programs);
            RuleProgram::step(&programs.collect::<Vec<_>>())
        });
        steps.collect()
    }
    /// Put together what has the same number, in the order of the numbers. Without one it is 0.
    fn numbered<T>(
        items: impl Iterator<Item = T>,
        number: impl Fn(&T) -> Option<&OrderedValue>,
    ) -> Vec<Vec<T>> {
        let zero = v::XSD_INTEGER.parse().expect("the datatype is an IRI");
        let zero = Literal::typed("0", zero).expect("0 is an integer");
        let zero = OrderedValue::of(&zero.as_ref()).expect("0 is a number");
        // Two numbers always have an order.
        let compare = |a: &T, b: &T| {
            let [a, b] = [a, b].map(|item| number(item).unwrap_or(&zero));
            a.compare(b).unwrap_or(Ordering::Equal)
        };
        // bounded: the rules of the shapes graph.
        let mut items: Vec<T> = items.collect();
        items.sort_by(compare);
        let mut groups: Vec<Vec<T>> = Vec::new();
        for item in items {
            match groups.last_mut() {
                Some(group) if compare(&group[0], &item).is_eq() => group.push(item),
                _ => groups.push(vec![item]),
            }
        }
        groups
    }
    /// One program in the order that SPARQL RL gives the rules, and the name of each.
    fn in_order(
        &self,
        set: &'g Term,
        selection: &Selection<'g>,
        rules: &[ShapeRule<'g>],
    ) -> Result<(RuleProgram, Vec<ShapeName>), ShapeError> {
        let limits = self.reader.limits;
        let set = Values {
            graph: self.reader.graph,
            id: set,
            role: Role::RuleSet,
        };
        let below = |class: &Iri<String>| self.reader.kinds.with_subclasses(class);
        // bounded: `RuleLimits::rules`.
        let mut all: Vec<Rule> = Vec::new();
        let mut names = Vec::new();
        for rule in rules {
            if !selection.ordered.contains(rule.values.id) {
                return Err(set.error(v::PROCESSOR, ShapeProblem::ProcessorOfSome));
            }
            if !rule.is_query() {
                return Err(set.error(v::PROCESSOR, ShapeProblem::ProcessorOfSparql));
            }
            if rule.condition.is_some() {
                return Err(rule.values.error(v::CONDITION, ShapeProblem::Unsupported));
            }
            for property in [v::LAYER, v::ORDER, v::RUN_ONCE] {
                if rule.values.all(property).next().is_some() {
                    return Err(rule.values.ill_formed(property, IllFormed::UpToProcessor));
                }
            }
            let width = rule.width(|class| below(class).len());
            Self::refuse_more_than(limits.rules(), all.len() + width, rule)?;
            all.extend(
                rule.rules(Some(&below), limits)?
                    .into_iter()
                    .map(|(rule, _)| rule),
            );
            names.resize(all.len(), rule.values.name());
        }
        let checked = RuleSet::of(all).check(limits);
        let checked = checked
            .map_err(|error| set.error(v::PROCESSOR, ShapeProblem::RuleSet(Box::new(error))))?;
        let executable = checked.executable(limits).map_err(|error| {
            let error = ConstructError::Execution(error);
            set.error(v::PROCESSOR, ShapeProblem::Query(Box::new(error)))
        })?;
        Ok((executable.program().as_ref().clone(), names))
    }
    fn refuse_more_than(
        limit: usize,
        rules: usize,
        rule: &ShapeRule<'g>,
    ) -> Result<(), ShapeError> {
        if rules > limit {
            let problem = ShapeProblem::TooManyRules(limit);
            return Err(rule.values.error(rule.main_property(), problem));
        }
        Ok(())
    }
    fn query(rule: &ShapeRule<'_>, error: ConstructError) -> ShapeError {
        let error = ShapeProblem::Query(Box::new(error));
        rule.values.error(rule.main_property(), error)
    }
}
