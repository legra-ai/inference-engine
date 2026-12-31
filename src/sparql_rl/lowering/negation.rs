use super::conjunction::Conjunction;
use super::rule::{RuleLowering, Step};
use super::symbols::Atoms;
use crate::sparql_rl::{Element, MatchedGraph, RuleElement};
use datalog_structural_model::{Literal, Rule, Term, VariableSymbol};
use std::collections::HashSet;

impl RuleLowering {
    /// `NOT`: a negated atom if its body is one pattern without triple terms and variables of
    /// its own, and otherwise a negated relation that has the values for which the body matches.
    pub fn negation(
        &mut self,
        elements: &[RuleElement],
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        if let [part] = elements
            && let Element::Triple(pattern) = &part.element
        {
            let atom = Atoms::pattern(graph).atom(pattern);
            let atom = atom.map_err(|reason| (part.position, reason))?;
            let is_plain = |term: &Term| !matches!(term, Term::TripleTerm(_));
            // A pattern that looks into triple terms needs more than one lookup.
            if atom.terms.iter().all(is_plain)
                && atom.variables().iter().all(|name| body.is_bound(name))
            {
                body.literals.push(Literal::Negative(atom));
                return Ok(());
            }
        }
        let names = ElementVariables::of(elements);
        let shared = |name: &&VariableSymbol| names.all.contains(*name);
        let shared: Vec<_> = body.variables().iter().filter(shared).cloned().collect();
        let mut inner = Conjunction::default();
        if !shared.iter().all(|name| names.matched.contains(name)) {
            // A filter reads a variable that only the outside gives a value.
            let solutions = self.solutions(body);
            inner.matches(solutions, || self.fresh());
        }
        if Conjunction::has_path(elements) {
            inner.starts_in(body, None);
        }
        self.sequence(elements, graph, &mut inner)?;
        let found = self.own_atom("not", &shared);
        self.rules.push(Rule::new(found.clone(), inner.literals));
        body.literals.push(Literal::Negative(found));
        Ok(())
    }
}

/// The variables in a sequence of patterns, filters and assignments, blank nodes
/// included.
// bounded: variables that one rule names.
#[derive(Default)]
pub(super) struct ElementVariables {
    /// Those that a pattern gives a value.
    pub matched: HashSet<VariableSymbol>,
    pub all: HashSet<VariableSymbol>,
}
impl ElementVariables {
    pub fn of(elements: &[RuleElement]) -> Self {
        let mut found = Self::default();
        for part in elements {
            match &part.element {
                Element::Triple(pattern) => {
                    pattern.visit_variables(&mut |name| found.add_matched(name.into()));
                    pattern.visit_blank_nodes(&mut |node| found.add_matched(node.into()));
                }
                Element::Path(path) => {
                    path.pattern
                        .visit_variables(&mut |name| found.add_matched(name.into()));
                    path.pattern
                        .visit_blank_nodes(&mut |node| found.add_matched(node.into()));
                }
                Element::Filter(condition) => found.add_read(condition),
                Element::Set(set) => {
                    found.add_read(&set.expression);
                    found.all.insert((&set.variable).into());
                }
                Element::Target(target) => {
                    let pattern = &target.pattern;
                    pattern.visit_variables(&mut |name| found.add_matched(name.into()));
                }
                // None of these can be inside a NOT or GROUP.
                Element::Not(_)
                | Element::Group(_)
                | Element::Combined(_)
                | Element::Conforming(_)
                | Element::Constructed(_) => {}
            }
        }
        found
    }
    fn add_matched(&mut self, name: VariableSymbol) {
        self.matched.insert(name.clone());
        self.all.insert(name);
    }
    fn add_read(&mut self, expression: &crate::sparql_syntax::Expression) {
        expression.visit_variables(&mut |name| {
            self.all.insert(name.into());
        });
    }
}
