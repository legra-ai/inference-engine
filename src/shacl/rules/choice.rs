//! The patterns that give the nodes of an expression.
use crate::sparql_rl::{
    Combined, Element, Expression, MatchedGraph, Negation, Position, PredicatePattern, RuleElement,
    Source, TermPattern, TriplePattern, Variable,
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
        let mut kept: Vec<RuleElement> = Vec::with_capacity(self.elements.len());
        for part in self.elements.iter().rev() {
            // What follows can go on from what a function gives.
            let result = match &part.element {
                Element::Set(set) => Some(&set.variable),
                Element::Combined(combined) if combined.is_always_there() => {
                    Some(&combined.variable)
                }
                _ => None,
            };
            if result.is_none_or(|result| kept.iter().any(|part| part.mentions(result))) {
                kept.push(part.clone());
            }
        }
        kept.reverse();
        kept
    }
    /// The same as patterns of which at least one has to match. One value for several nodes is
    /// there if any of these is.
    pub fn presences(&self) -> Vec<Vec<RuleElement>> {
        let presence = self.presence();
        match &presence[..] {
            [
                RuleElement {
                    element: Element::Combined(combined),
                    ..
                },
            ] => {
                let sources = combined.sources.iter().map(Self::from);
                sources.flat_map(|source| source.presences()).collect()
            }
            _ => vec![presence],
        }
    }
    pub(super) const fn is_constant(&self) -> bool {
        self.elements.is_empty() && !matches!(self.node, TermPattern::Variable(_))
    }
    /// Whether the node or its pattern has a variable.
    pub(super) fn mentions(&self, wanted: &Variable) -> bool {
        matches!(&self.node, TermPattern::Variable(node) if node == wanted)
            || self.elements.iter().any(|part| part.mentions(wanted))
    }
}
impl From<&Source> for Choice {
    fn from(source: &Source) -> Self {
        Self {
            elements: source.elements.clone(),
            node: source.node.clone(),
        }
    }
}
impl Combined {
    /// Whether one of its nodes is there for every graph and focus node.
    fn is_always_there(&self) -> bool {
        let mut sources = self.sources.iter().map(Choice::from);
        sources.any(|source| source.presence().is_empty())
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
impl RuleElement {
    /// Whether a variable is anywhere in it.
    pub(super) fn mentions(&self, wanted: &Variable) -> bool {
        let any = |parts: &[Self]| parts.iter().any(|part| part.mentions(wanted));
        match &self.element {
            Element::Filter(condition) => condition.mentions(wanted),
            Element::Set(set) => set.variable == *wanted || set.expression.mentions(wanted),
            Element::Not(negation) => any(&negation.body),
            Element::Group(group) => {
                let mut results = group.aggregates.iter();
                group.keys.contains(wanted)
                    || results.any(|one| one.variable == *wanted)
                    || any(&group.pattern)
            }
            Element::Combined(combined) => {
                combined.keys.contains(wanted) || combined.variable == *wanted
            }
            _ => self.has(wanted),
        }
    }
}
impl Expression {
    fn mentions(&self, wanted: &Variable) -> bool {
        let mut has = false;
        self.visit_variables(&mut |variable| has |= variable == wanted);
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
