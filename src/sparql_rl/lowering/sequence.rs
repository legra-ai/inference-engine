use super::conditions::Truth;
use super::conjunction::Conjunction;
use super::expressions::Lowered;
use super::plain::Plain;
use super::rule::{RuleLowering, Step};
use super::symbols::Atoms;
use crate::reasoning::{CONFORMING, CONSTRUCTED, SUBCLASSES};
use crate::sparql_rl::{Conforming, Constructed, Element, MatchedGraph, RuleElement, Target};
use crate::sparql_syntax::Expression;
use datalog_structural_model::{
    Atom, BindExpr, BuiltinFilter, Literal, PredicateSymbol, Term, VariableSymbol,
};

impl RuleLowering {
    /// Add the elements of a sequence to a body.
    pub fn sequence(
        &mut self,
        elements: &[RuleElement],
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        if Conjunction::has_path(elements) {
            return self.sequence_with_paths(elements, graph, body);
        }
        for part in elements {
            let here = |reason| (part.position, reason);
            match &part.element {
                Element::Triple(pattern) => {
                    let atom = Atoms::pattern(graph).atom(pattern).map_err(here)?;
                    body.matches(atom, || self.fresh());
                }
                Element::Path(_) => unreachable!("the other sequence takes the paths out"),
                Element::Filter(condition) => self.filter(condition, body).map_err(here)?,
                Element::Set(set) => {
                    let expr = set.expression.value().map_err(here)?;
                    let var = VariableSymbol::from(&set.variable);
                    body.bind_calculated(var.clone());
                    body.literals.push(Literal::Bind { var, expr });
                }
                Element::Not(negation) => {
                    let graph = Self::inner_graph(graph, negation.graph);
                    self.negation(&negation.body, graph, body)?;
                }
                Element::Group(group) => self.group(group, graph, body)?,
                Element::Combined(combined) => self.combined(combined, graph, body)?,
                Element::Target(target) => self.target(target, body).map_err(here)?,
                Element::Conforming(Conforming { node, condition }) => {
                    let conforming = Atom {
                        predicate: PredicateSymbol::new(format!("{CONFORMING}{condition}")),
                        terms: vec![Atoms::pattern(graph).term(node, 0).map_err(here)?],
                    };
                    body.matches(conforming, || self.fresh());
                }
                Element::Constructed(constructed) => {
                    let Constructed {
                        query,
                        triple,
                        variables,
                    } = constructed;
                    let variables = variables.iter().flatten();
                    let constructed = Atom {
                        predicate: PredicateSymbol::new(format!("{CONSTRUCTED}{query}:{triple}")),
                        terms: variables
                            .map(|variable| Term::Variable(variable.into()))
                            .collect(),
                    };
                    body.matches(constructed, || self.fresh());
                }
            }
        }
        Ok(())
    }
    fn target(&mut self, target: &Target, body: &mut Conjunction) -> Lowered<()> {
        let atom = Atoms::pattern(MatchedGraph::Everything).atom(&target.pattern)?;
        if let Some(class) = &target.class {
            // The executor fills this relation.
            let below = format!("{SUBCLASSES}{class}");
            let below = Atom {
                predicate: PredicateSymbol::new(below),
                terms: atom.terms[2..].to_vec(),
            };
            body.matches(below, || self.fresh());
        }
        body.matches(atom, || self.fresh());
        Ok(())
    }
    fn filter(&mut self, condition: &Expression, body: &mut Conjunction) -> Lowered<()> {
        let condition = condition.condition()?;
        if let Some(filter) = Plain::filter(&condition) {
            body.literals.push(Literal::Filter(filter));
            return Ok(());
        }
        // Calculate it as a value, so that an error in one part of an OR stays there.
        let var = self.fresh();
        let is_true = BuiltinFilter::Eq(Term::Variable(var.clone()), Truth::constant(true)?);
        let expr = BindExpr::Boolean(Box::new(condition));
        body.literals.push(Literal::Bind { var, expr });
        body.literals.push(Literal::Filter(is_true));
        Ok(())
    }
}
