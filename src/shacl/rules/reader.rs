//! From a shapes graph to programs.
use super::{
    InferenceRules, Purpose,
    prefixes::Declarations,
    rule::{RuleReader, ShapeRule},
    selection::{Selection, Selector},
};
use crate::{
    reasoning::RuleProgram,
    shacl::{
        IllFormed, OrderedValue, ShapeError, ShapeName, ShapeProblem, ShapesGraph,
        discovery::Kinds, error::Role, values::Values, vocabulary as v,
    },
    sparql_rl::{ConstructError, Rule, RuleLimits, RuleSet},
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
        let (layers, names) = match selection.ordered_by {
            Some(set)
                if rules
                    .iter()
                    .any(|rule| selection.ordered.contains(rule.values.id)) =>
            {
                let (program, names) = self.in_order(set, &selection, &rules)?;
                (vec![program], names)
            }
            _ => (self.in_layers(&rules)?, Vec::new()),
        };
        Ok(Some(InferenceRules::new(
            graph,
            rules.len(),
            &layers,
            names,
        )))
    }
    /// One program for each layer.
    fn in_layers(&self, rules: &[ShapeRule<'g>]) -> Result<Vec<RuleProgram>, ShapeError> {
        let limits = self.reader.limits;
        let zero = v::XSD_INTEGER.parse().expect("the datatype is an IRI");
        let zero = Literal::typed("0", zero).expect("0 is an integer");
        let zero = OrderedValue::of(&zero.as_ref()).expect("0 is a number");
        let number = |rule: &ShapeRule<'_>| rule.layer.clone().unwrap_or_else(|| zero.clone());
        let mut numbered: Vec<_> = rules.iter().map(|rule| (number(rule), rule)).collect();
        // Two numbers always have an order.
        let compare = |a: &OrderedValue, b: &OrderedValue| a.compare(b).unwrap_or(Ordering::Equal);
        numbered.sort_by(|(a, _), (b, _)| compare(a, b));
        let mut layers = Vec::new();
        let mut index = 0;
        for layer in numbered.chunk_by(|(a, _), (b, _)| compare(a, b).is_eq()) {
            let mut program = RuleProgram::default();
            for (_, rule) in layer {
                if rule.runs_once {
                    // It can miss what its layer infers later.
                    let problem = ShapeProblem::Unsupported;
                    return Err(rule.values.error(v::RUN_ONCE, problem));
                }
                Self::refuse_more_than(limits.rules(), index + rule.width(|_| 1), rule)?;
                for one in rule.rules(None)? {
                    let compiled = one.compile(index, limits);
                    let compiled = compiled.map_err(|error| Self::query(rule, error))?;
                    program = program.extended_by(&compiled);
                    index += 1;
                }
            }
            layers.push(program);
        }
        Ok(layers)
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
            for property in [v::LAYER, v::ORDER, v::RUN_ONCE] {
                if rule.values.all(property).next().is_some() {
                    return Err(rule.values.ill_formed(property, IllFormed::UpToProcessor));
                }
            }
            let width = rule.width(|class| below(class).len());
            Self::refuse_more_than(limits.rules(), all.len() + width, rule)?;
            all.extend(rule.rules(Some(&below))?);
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
            return Err(rule.values.error(v::CONSTRUCT, problem));
        }
        Ok(())
    }
    fn query(rule: &ShapeRule<'_>, error: ConstructError) -> ShapeError {
        let error = ShapeProblem::Query(Box::new(error));
        rule.values.error(v::CONSTRUCT, error)
    }
}
