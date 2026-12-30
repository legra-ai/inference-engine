//! The patterns that give the nodes of an expression.
use crate::sparql_rl::{
    Element, MatchedGraph, Negation, Position, PredicatePattern, RuleElement, TermPattern,
    TriplePattern, Variable,
};

/// Nodes that one pattern gives.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Choice {
    // bounded: by the size of one expression.
    pub elements: Vec<RuleElement>,
    /// A constant, or a variable that the pattern gives a value.
    pub node: TermPattern,
}
impl Choice {
    /// A node that is always there.
    pub const fn of(node: TermPattern) -> Self {
        Self {
            elements: Vec::new(),
            node,
        }
    }
    /// The variable of the node, if it is calculated or counted, so that no pattern has it.
    pub fn calculated(&self) -> Option<Variable> {
        match &self.node {
            TermPattern::Variable(node) if !self.elements.iter().any(|part| part.has(node)) => {
                Some(node.clone())
            }
            _ => None,
        }
    }
    /// What has to match for the node to be there. A function has a result, or the run fails.
    pub fn presence(&self) -> Vec<RuleElement> {
        let elements = self.elements.iter();
        let patterns = elements.filter(|part| match &part.element {
            // A pattern can go on from what a function gives.
            Element::Set(set) => self.elements.iter().any(|part| part.has(&set.variable)),
            _ => true,
        });
        patterns.cloned().collect()
    }
}
impl Element {
    /// In no text.
    pub(super) const fn here(self) -> RuleElement {
        RuleElement {
            position: Position::START,
            element: self,
        }
    }
    pub(super) const fn absence(body: Vec<RuleElement>) -> Self {
        Self::Not(Negation {
            graph: MatchedGraph::Everything,
            body,
        })
    }
}
impl RuleElement {
    /// Whether it can be inside a `NOT` or `GROUP`: the engine has no absence of an absence or
    /// of a number.
    pub(super) const fn is_plain(&self) -> bool {
        matches!(
            self.element,
            Element::Triple(_) | Element::Path(_) | Element::Target(_)
        )
    }
    /// Change the variables of a pattern. Only what is plain has some to change.
    pub(super) fn rename(&mut self, rename: &mut impl FnMut(&mut Variable)) {
        match &mut self.element {
            Element::Triple(pattern) => pattern.rename(rename),
            Element::Path(path) => {
                path.pattern.subject.rename(rename);
                path.pattern.object.rename(rename);
            }
            Element::Target(target) => target.pattern.rename(rename),
            _ => {}
        }
    }
    /// Whether it is a pattern with this variable.
    pub(super) fn has(&self, wanted: &Variable) -> bool {
        let mut has = false;
        let mut look = |variable: &Variable| has |= variable == wanted;
        match &self.element {
            Element::Triple(pattern) => pattern.visit_variables(&mut look),
            Element::Path(path) => path.pattern.visit_variables(&mut look),
            Element::Target(target) => target.pattern.visit_variables(&mut look),
            _ => {}
        }
        has
    }
}
impl TriplePattern {
    fn rename(&mut self, rename: &mut impl FnMut(&mut Variable)) {
        self.subject.rename(rename);
        if let PredicatePattern::Variable(variable) = &mut self.predicate {
            rename(variable);
        }
        self.object.rename(rename);
    }
}
impl TermPattern {
    fn rename(&mut self, rename: &mut impl FnMut(&mut Variable)) {
        match self {
            Self::Variable(variable) => rename(variable),
            Self::Triple(triple) => triple.rename(rename),
            Self::Iri(_) | Self::Literal(_) | Self::BlankNode(_) => {}
        }
    }
}
