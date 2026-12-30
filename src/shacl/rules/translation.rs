//! From node expressions to the rules for one place.
use super::{checks::Checks, evaluation::Evaluation, place::Place};
use crate::shacl::{ShapeError, ShapeProblem, functions::Known, values::Values, vocabulary as v};
use crate::sparql_rl::{
    Element, MatchedGraph, Position, Rule, RuleElement, RuleFocus, RuleLimits, Target, TermPattern,
    TriplePattern,
};
use iri_rfc3987::Iri;

/// Writes the rules of one rule or shape for the nodes of one place.
pub(super) struct Translation<'g, 'l> {
    pub evaluation: Evaluation<'g>,
    /// What gives the focus nodes.
    // bounded: by the size of the paths in one shape.
    pub start: Vec<RuleElement>,
    runs_for: RuleFocus,
    limits: &'l RuleLimits,
}
impl<'g, 'l> Translation<'g, 'l> {
    pub fn new(
        owner: Values<'g>,
        place: &Place,
        known: &'g Known<'g>,
        limits: &'l RuleLimits,
    ) -> Self {
        let mut start = Vec::new();
        let (focus, runs_for) = match place {
            Place::Global => (None, RuleFocus::Graph),
            Place::Node(node) => (Some(node.term()), RuleFocus::Node(node.clone())),
            Place::Pattern(pattern) => {
                start.push(Element::Target(pattern.as_ref().clone()).here());
                let this = TermPattern::Variable(Target::node());
                (Some(this), RuleFocus::Target)
            }
        };
        Self {
            evaluation: Evaluation::new(owner, known, focus, limits.rules()),
            start,
            runs_for,
            limits,
        }
    }
    /// A rule that concludes a triple for each match of some parts together.
    pub fn rule<'e>(
        &self,
        name: Option<&Iri<String>>,
        head: TriplePattern,
        parts: impl IntoIterator<Item = &'e Vec<RuleElement>>,
    ) -> Result<(Rule, RuleFocus), ShapeError> {
        let parts: Vec<_> = parts.into_iter().flatten().cloned().collect();
        // The engine makes a new term for each match of what stands before. An expression is
        // evaluated once for a focus node, however many ways lead to a condition in it. All
        // rules for it have the same terms at the same places, so two of them are never one.
        let made = &self.evaluation.made;
        let last = made.iter().rposition(|term| parts.contains(term));
        let made = &made[..last.map_or(0, |last| last + 1)];
        let parts = parts.iter().filter(|part| !made.contains(part));
        let body: Vec<_> = self
            .start
            .iter()
            .chain(made)
            .chain(parts)
            .cloned()
            .collect();
        if body.len() > self.limits.body_elements() {
            let owner = self.evaluation.rule;
            return Err(owner.error(v::OBJECT, ShapeProblem::TooLarge));
        }
        let rule = Rule {
            position: Position::START,
            source: None,
            name: name.cloned(),
            head: vec![head],
            graph: MatchedGraph::Everything,
            body,
        };
        Ok((rule, self.runs_for.clone()))
    }
    /// The rules that find out whether an expression so far has failed.
    pub fn checks(mut self, known: &mut Checks) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        // bounded: `RuleLimits::rules`.
        let checks = std::mem::take(&mut self.evaluation.checks);
        let mut rules = Vec::with_capacity(checks.len());
        for check in &checks {
            let focus = self.evaluation.focus.clone();
            let head = known.number(self.evaluation.rule, check, focus);
            rules.push(self.rule(None, head, [&check.elements])?);
        }
        Ok(rules)
    }
}
