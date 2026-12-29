//! From a shapes graph to programs.
use super::{
    InferenceRules, Purpose,
    checks::Checks,
    derived::DerivedReader,
    endless::Endless,
    evaluated::RuleQuery,
    rule::{RuleReader, ShapeRule},
    selection::{Selection, Selector},
    temporary::Temporary,
    unmade::Unmade,
};
use crate::{
    reasoning::{Layer, LayeredProgram, RuleProgram},
    shacl::{
        IllFormed, OrderedValue, ShapeError, ShapeName, ShapeProblem, ShapesGraph,
        conditions::ConditionsReader, discovery::Kinds, error::Role, functions::Known,
        prefixes::Declarations, values::Values, vocabulary as v,
    },
    sparql_rl::{ConstructError, Growth, Origin, Rule, RuleFocus, RuleLimits, RuleSet},
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use std::{cmp::Ordering, collections::HashSet};

/// The layers of a program, and what the engine has to know about them.
struct Layered {
    // bounded: the rules of the shapes graph.
    layers: Vec<Layer<RuleProgram>>,
    checks: Checks,
    // bounded: as the layers.
    queries: Vec<RuleQuery>,
    temporary: Temporary,
    endless: Vec<Endless>,
}
pub(super) struct RulesReader<'g> {
    reader: RuleReader<'g>,
}
impl<'g> RulesReader<'g> {
    pub fn new(graph: &'g ShapesGraph, limits: &'g RuleLimits) -> Self {
        let kinds = Kinds::new(graph);
        let derived = RuleReader::derived(graph);
        Self {
            reader: RuleReader {
                graph,
                prefixes: Declarations::new(graph, &kinds),
                known: Known::new(graph, &kinds, derived),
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
            let is_ordered = selection.ordered_by.is_some() && selection.ordered.contains(id);
            rules.extend(self.reader.rule(id, is_ordered)?);
        }
        if rules.is_empty() {
            return Ok(None);
        }
        let values = rules.iter().map(|rule: &ShapeRule<'_>| rule.values);
        let mut conditions = ConditionsReader::new(graph, kinds, values)?;
        for rule in &mut rules {
            rule.condition = match rule.evaluated() {
                Some(_) if rule.owners.is_empty() => None,
                Some(_) => Some(conditions.number_of_targets(rule.values, &rule.owners)?),
                None => conditions.number(rule.values, &rule.owners)?,
            };
        }
        let unmade = rules.iter().flat_map(|rule| {
            let missing = rule.evaluated().map(RuleQuery::without_value);
            missing.into_iter().flatten().map(|variable| Unmade {
                rule: rule.values.name(),
                variable: variable.clone(),
            })
        });
        let unmade = unmade.collect();
        let program = match selection.ordered_by {
            Some(set)
                if rules
                    .iter()
                    .any(|rule| selection.ordered.contains(rule.values.id)) =>
            {
                let (program, names) = self.in_order(set, &selection, &rules)?;
                InferenceRules::new(LayeredProgram::new(&[Layer::Together(program)]), names)
            }
            _ => self.in_layers(&rules)?,
        };
        Ok(Some(InferenceRules {
            rules: rules.len(),
            hierarchy: graph.hierarchy(),
            conditions: conditions.finish(),
            unmade,
            ..program
        }))
    }
    /// The layers one after the other. If some facts are no result, they run in steps, with
    /// which the engine can tell those from the others.
    fn in_layers(&self, rules: &[ShapeRule<'g>]) -> Result<InferenceRules, ShapeError> {
        let expects = rules.iter().any(|rule| !rule.expected.is_empty());
        let mut read = self.layers(rules, expects)?;
        let mut if_temporary = None;
        if !expects && read.temporary > Temporary::Never {
            let in_steps = self.layers(rules, true)?;
            match read.temporary {
                Temporary::Always => read = in_steps,
                _ => if_temporary = Some(LayeredProgram::new(&in_steps.layers).taking_back()),
            }
        }
        let takes_back = expects || read.temporary == Temporary::Always;
        let program = LayeredProgram::new(&read.layers);
        Ok(InferenceRules {
            checks: read.checks.0,
            queries: read.queries,
            endless: read.endless,
            if_temporary,
            ..InferenceRules::new(
                match takes_back {
                    true => program.taking_back(),
                    false => program,
                },
                Vec::new(),
            )
        })
    }
    /// The program of each layer.
    fn layers(&self, rules: &[ShapeRule<'g>], only_steps: bool) -> Result<Layered, ShapeError> {
        let limits = self.reader.limits;
        let mut checks = Checks::default();
        let (mut temporary, mut makes_names) = (Temporary::Never, false);
        let mut layers = Vec::new();
        let mut queries = Vec::new();
        let mut endless = Vec::new();
        let mut index = 0;
        for layer in Self::numbered(rules.iter(), |rule| rule.layer.as_ref()) {
            // bounded: the rules of the shapes graph, as all lists here.
            let mut compiled = Vec::with_capacity(layer.len());
            let mut in_steps = only_steps;
            // The rules that run as often as there is something new, and their names.
            let (mut repeated, mut names) = (Vec::new(), Vec::new());
            let expected = layer.iter().flat_map(|rule| &rule.expected).collect();
            let expected = self.expected(&expected, &mut index, &mut checks)?;
            for rule in layer {
                Self::refuse_more_than(limits.rules(), index + rule.width(|_| 1), rule)?;
                in_steps |= rule.runs_once;
                let owner = index;
                let mut programs = Vec::new();
                let mut rules = rule.rules(None, &self.reader.known, limits, &mut checks)?;
                if let Some(query) = rule.evaluated() {
                    let own = rule.rules_of_query(queries.len()).into_iter();
                    rules.extend(own.map(|rule| (rule, RuleFocus::Graph)));
                    queries.push(query.of(owner, rule.condition));
                }
                Self::refuse_more_than(limits.rules(), index + rules.len(), rule)?;
                for (one, focus) in rules {
                    in_steps |= one.depends_on_order();
                    temporary = temporary.max(one.marks_temporary());
                    makes_names |= one.makes_names();
                    let program = one.compile(index, &Origin { owner, focus }, limits);
                    programs.push(program.map_err(|error| Self::query(rule, error))?);
                    index += 1;
                    if !rule.runs_once {
                        repeated.push(one);
                        names.push(rule);
                    }
                }
                compiled.push((rule, programs));
            }
            endless.extend(self.endless(repeated, &names));
            layers.push(match in_steps {
                true => {
                    let (once, repeated) =
                        compiled.into_iter().partition(|(rule, _)| rule.runs_once);
                    Layer::InSteps {
                        expected,
                        once: Self::steps(once),
                        repeated: Self::steps(repeated),
                    }
                }
                false => {
                    let programs = compiled.iter().flat_map(|(_, programs)| programs);
                    Layer::Together(RuleProgram::default().extended_by(programs))
                }
            });
        }
        if temporary == Temporary::IfNamed && makes_names {
            temporary = Temporary::Always;
        }
        Ok(Layered {
            layers,
            checks,
            queries,
            temporary,
            endless,
        })
    }
    /// Which rules of a layer may go on for ever. The rule of the shapes graph for each is at the same place in `owners`.
    fn endless(&self, rules: Vec<Rule>, owners: &[&ShapeRule<'g>]) -> Vec<Endless> {
        let below = |class: &Iri<String>| self.reader.kinds.with_subclasses(class);
        let circles = Growth::circles(&rules, &below, self.reader.limits);
        // Nothing needs them any more, and there can be many.
        drop(rules);
        let mut endless: Vec<_> = circles
            .into_iter()
            .map(|circle| {
                let rules = circle.into_iter().map(|rule| owners[rule].values.name());
                let mut rules: Vec<_> = rules.collect();
                rules.dedup();
                Endless { rules }
            })
            .collect();
        // A rule can be there once for each of its targets.
        endless.dedup();
        endless
    }
    /// The step that calculates the values which a layer expects. `None` if no shape does.
    fn expected(
        &self,
        properties: &HashSet<&Iri<String>>,
        index: &mut usize,
        checks: &mut Checks,
    ) -> Result<Option<RuleProgram>, ShapeError> {
        if properties.is_empty() {
            return Ok(None);
        }
        let limits = self.reader.limits;
        let reader = DerivedReader {
            rules: &self.reader,
        };
        // bounded: `RuleLimits::rules`.
        let mut programs = Vec::new();
        for shape in reader.read(properties, checks)? {
            let owner = *index;
            for (one, focus) in shape.rules {
                let error = |problem| shape.owner.error(v::PATH, problem);
                if *index >= limits.rules() {
                    return Err(error(ShapeProblem::TooManyRules(limits.rules())));
                }
                let program = one.compile(*index, &Origin { owner, focus }, limits);
                let program =
                    program.map_err(|problem| error(ShapeProblem::Query(Box::new(problem))));
                programs.push(program?);
                *index += 1;
            }
        }
        Ok((!programs.is_empty()).then(|| RuleProgram::step(&programs)))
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
        // Rules in SPARQL have none.
        let mut checks = Checks::default();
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
            for property in [v::LAYER, v::ORDER, v::RUN_ONCE, v::EXPECTED] {
                if rule.values.all(property).next().is_some() {
                    return Err(rule.values.ill_formed(property, IllFormed::UpToProcessor));
                }
            }
            let width = rule.width(|class| below(class).len());
            Self::refuse_more_than(limits.rules(), all.len() + width, rule)?;
            all.extend(
                rule.rules(Some(&below), &self.reader.known, limits, &mut checks)?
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
