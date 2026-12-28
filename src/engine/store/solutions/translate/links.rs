use super::{
    super::{
        plan::{Link, Node},
        slot::Slot,
    },
    names::Names,
};
use crate::sparql_syntax::{
    NegatedSet, Path, PredicatePattern, TermPattern, TriplePattern, TriplesItem,
};
use rdf_structural_model::Term;

impl Names {
    pub fn links(&mut self, items: &[TriplesItem]) -> Vec<Link> {
        let mut links = Vec::new();
        for item in items {
            match item {
                TriplesItem::Triple(triple) => {
                    let nodes = self.nodes(triple, &mut links);
                    links.push(Link::Triple(nodes));
                }
                TriplesItem::Path(path) => {
                    let from = self.node(&path.subject, &mut links);
                    let to = self.node(&path.object, &mut links);
                    self.path(from, &path.path, to, Self::between, &mut links);
                }
            }
        }
        links
    }
    fn nodes(&mut self, triple: &TriplePattern, links: &mut Vec<Link>) -> [Node; 3] {
        let predicate = match &triple.predicate {
            PredicatePattern::Variable(variable) => Node::Slot(self.variable(variable)),
            PredicatePattern::Iri(iri) => Node::Constant(self.constant(Term::Iri(iri.clone()))),
        };
        let subject = self.node(&triple.subject, links);
        [subject, predicate, self.node(&triple.object, links)]
    }
    fn node(&mut self, term: &TermPattern, links: &mut Vec<Link>) -> Node {
        if let Some(term) = term.ground() {
            return Node::Constant(self.constant(term));
        }
        Node::Slot(match term {
            TermPattern::Variable(variable) => self.variable(variable),
            TermPattern::BlankNode(node) => self.blank_node(node),
            TermPattern::Triple(triple) => {
                // As deep as the parser allows terms to be.
                let term = self.fresh();
                let nodes = self.nodes(triple, links);
                links.push(Link::Quoted(term, nodes));
                term
            }
            TermPattern::Iri(_) | TermPattern::Literal(_) => self.fresh(),
        })
    }
    /// Split a path where equal solutions can come from different ways, or where each step is
    /// the same as a triple. `between` gives the variable between two steps: inside of `^` and `|`
    /// a sequence has only its ends in its solutions (SPARQL 1.2, 18.5).
    fn path(
        &mut self,
        from: Node,
        path: &Path,
        to: Node,
        between: fn(&mut Self) -> Slot,
        links: &mut Vec<Link>,
    ) {
        match path {
            Path::Predicate(iri) => {
                let property = self.constant(Term::Iri(iri.clone()));
                links.push(Link::Triple([from, Node::Constant(property), to]));
            }
            Path::Inverse(path) => self.path(to, path, from, Self::fresh, links),
            Path::Sequence(steps) => {
                let mut at = from;
                for (step, place) in steps.iter().zip(1..) {
                    let next = if place == steps.len() {
                        to
                    } else {
                        Node::Slot(between(self))
                    };
                    self.path(at, step, next, between, links);
                    at = next;
                }
            }
            Path::Alternative(parts) => {
                let parts = parts.iter().map(|part| {
                    let mut links = Vec::new();
                    self.path(from, part, to, Self::fresh, &mut links);
                    links
                });
                let parts = parts.collect();
                links.push(Link::Alternatives(parts));
            }
            Path::Negated(NegatedSet {
                forwards: forwards @ Some(_),
                backwards: backwards @ Some(_),
            }) => {
                let one = |forwards: &Option<_>, backwards: &Option<_>| {
                    Path::Negated(NegatedSet {
                        forwards: forwards.clone(),
                        backwards: backwards.clone(),
                    })
                };
                let both = [one(forwards, &None), one(&None, backwards)];
                self.path(from, &Path::Alternative(both.into()), to, between, links);
            }
            Path::Repeated(..) | Path::Negated(_) => {
                path.visit_properties(&mut |iri| self.property(iri));
                links.push(Link::Walk {
                    from,
                    path: path.clone(),
                    to,
                });
            }
        }
    }
}
