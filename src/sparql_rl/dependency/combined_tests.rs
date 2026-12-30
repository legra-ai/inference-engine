//! What a value of several patterns reads.
use super::{DependencyGraph, DependencyKind};
use crate::sparql_rl::{Combined, Element, ParseOptions, RuleElement, RuleLimits, RuleSet, Source};
use crate::sparql_syntax::{AggregateFunction, TermPattern, Variable};
use datalog_structural_model::RuleIndex;

/// The last rule waits for the rules of both patterns.
#[test]
fn a_combined_value_reads_all_its_patterns() {
    let limits = RuleLimits::standard();
    let text = "PREFIX : <http://example.org/>
        RULE { ?x :p ?n } WHERE { ?x :a ?n }
        RULE { ?x :q ?n } WHERE { ?x :b ?n }
        RULE { ?x :unread ?n } WHERE { ?x :c ?n }
        RULE { ?x :r ?n } WHERE { ?x :p ?n . ?x :q ?n }";
    let mut set = RuleSet::parse(text, &ParseOptions::default(), &limits).unwrap();
    let last = set.rules.last_mut().unwrap();
    let position = last.position;
    let node = Variable::new("n".to_owned());
    let sources = last.body.drain(..).map(|pattern| Source {
        elements: vec![pattern],
        node: TermPattern::Variable(node.clone()),
    });
    let combined = Combined {
        position,
        keys: vec![Variable::new("x".to_owned())],
        sources: sources.collect(),
        function: AggregateFunction::Sum,
        variable: node.clone(),
    };
    assert_eq!(combined.sources.len(), 2);
    last.body.push(RuleElement {
        position,
        element: Element::Combined(combined),
    });
    let graph = DependencyGraph::new(&set.rules, &limits).unwrap();
    let read = graph.of(RuleIndex::new(3)).iter();
    let read: Vec<_> = read.map(|one| (one.on.get(), one.kind)).collect();
    let closed = DependencyKind::Closed;
    assert_eq!(read, [(0, closed), (1, closed)]);
}
