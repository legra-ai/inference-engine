use super::{
    super::{
        plan::{Calculation, Node, Operand, Select},
        plan_construct::{Naming, Template},
        rows::WIDEST,
        slot::{Slot, Slots},
        unsupported::{Construct, UnsupportedQuery},
    },
    names::{Names, Translated},
};
use crate::{
    expressions::{Expression, Function, NewTerm},
    sparql_syntax::{
        BlankNode, PredicatePattern, TermPattern, TriplePattern,
        query::{self, Projected, Projection},
    },
};
use rdf_structural_model::Term;
use std::collections::HashMap;

/// A template while it is translated.
struct Making<'n> {
    names: &'n mut Names,
    template: Template,
    /// What the blank nodes belong to.
    naming: Naming,
    /// Those of the pattern have nothing to do with them.
    // bounded: by the text of one query.
    blank_nodes: HashMap<BlankNode, Slot>,
}
impl Names {
    /// What new terms belong to that are made for solutions with these variables.
    pub fn naming(&mut self, variables: &Slots) -> Naming {
        self.made.other_solutions();
        Naming {
            place: self.made.solution(),
            columns: self.columns.clone(),
            variables: variables.clone(),
            number: self.fresh(),
        }
    }
    pub fn construct(
        &mut self,
        select: &query::Select,
        triples: &[TriplePattern],
    ) -> Translated<(Select, Template)> {
        let position = select.position;
        let has_blank_nodes = triples.iter().any(TriplePattern::has_blank_node);
        // bounded: by the text of one query.
        let mut variables = Vec::new();
        for triple in triples {
            triple.visit_variables(&mut |variable| {
                variables.push(Projected {
                    position,
                    variable: variable.clone(),
                    value: None,
                });
            });
        }
        let all = has_blank_nodes.then_some(Projection::All);
        let mut select = self.select(&query::Select {
            // They belong to the whole solution.
            projection: all.unwrap_or_else(|| Projection::Some(variables.clone())),
            ..select.clone()
        })?;
        if has_blank_nodes {
            // A value from outside can be there without a pattern that has the variable.
            let variables = variables.into_iter().map(|one| one.variable);
            let own = variables.map(|variable| (variable.clone(), self.variable(&variable)));
            select.projection.extend(own);
        }
        let projected = select.projected();
        let naming = self.naming(&projected);
        let mut making = Making {
            template: Template::default(),
            blank_nodes: HashMap::new(),
            names: self,
            naming,
        };
        for triple in triples {
            let triple = making.triple(triple);
            making.template.triples.push(triple);
        }
        let Making {
            template, naming, ..
        } = making;
        let added = if has_blank_nodes { naming.added() } else { 0 };
        if projected.len() + template.calculated.len() + added + 2 > WIDEST || !self.has_room() {
            return Err(UnsupportedQuery {
                position,
                construct: Construct::TooManyVariables { most: WIDEST - 2 },
            });
        }
        Ok((select, template))
    }
}
impl TermPattern {
    fn has_blank_node(&self) -> bool {
        match self {
            Self::BlankNode(_) => true,
            Self::Triple(triple) => triple.has_blank_node(),
            Self::Iri(_) | Self::Literal(_) | Self::Variable(_) => false,
        }
    }
}
impl TriplePattern {
    fn has_blank_node(&self) -> bool {
        self.subject.has_blank_node() || self.object.has_blank_node()
    }
}
impl Making<'_> {
    fn triple(&mut self, triple: &TriplePattern) -> [Node; 3] {
        let subject = self.node(&triple.subject);
        let predicate = match &triple.predicate {
            PredicatePattern::Variable(variable) => Node::Slot(self.names.variable(variable)),
            PredicatePattern::Iri(iri) => {
                Node::Constant(self.names.constant(Term::Iri(iri.clone())))
            }
        };
        [subject, predicate, self.node(&triple.object)]
    }
    fn node(&mut self, term: &TermPattern) -> Node {
        if let Some(term) = term.ground() {
            return Node::Constant(self.names.constant(term));
        }
        Node::Slot(match term {
            TermPattern::Variable(variable) => self.names.variable(variable),
            TermPattern::BlankNode(node) => {
                if let Some(slot) = self.blank_nodes.get(node) {
                    return Node::Slot(*slot);
                }
                let mut value = Expression::new_term(NewTerm::BlankNode);
                let (rule, solution) = (self.names.rule, self.naming.solution());
                value.own_new_terms(rule, &mut self.names.made, &solution);
                let slot = self.calculated(value, Some(self.naming.clone()));
                self.blank_nodes.insert(node.clone(), slot);
                slot
            }
            TermPattern::Triple(triple) => {
                // As deep as the parser allows terms to be.
                let parts = self.triple(triple).map(|node| match node {
                    Node::Slot(slot) => Operand::Variable(slot),
                    Node::Constant(constant) => {
                        Operand::Constant(self.names.terms[constant.0].clone())
                    }
                });
                let parts = parts.map(Expression::Operand).into();
                self.calculated(Expression::Call(Function::Triple, parts), None)
            }
            // Not in a triple term that RDF has.
            TermPattern::Iri(_) | TermPattern::Literal(_) => self.names.fresh(),
        })
    }
    fn calculated(&mut self, expression: Expression<Operand>, naming: Option<Naming>) -> Slot {
        let slot = self.names.fresh();
        let value = Calculation {
            expression,
            exists: Vec::new(),
            naming,
        };
        self.template.calculated.push((value, slot));
        slot
    }
}
