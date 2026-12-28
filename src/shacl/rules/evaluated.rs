//! Queries that the store evaluates, as no other rules say the same.
use super::template::Arguments;
use crate::{
    engine::{PreparedQuery, UnsupportedQuery},
    shacl::{ShapeError, ShapeProblem, prefixes::Declarations, values::Values, vocabulary as v},
    sparql_rl::{
        BoundValue, Constructed, Element, MatchedGraph, PredicatePattern, Rule, Target,
        TermPattern, TriplePattern, Variable,
    },
    sparql_syntax::{
        ParseOptions,
        query::{Prebound, Query, QueryForm},
    },
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::BTreeSet;

/// The query of a rule, with everything that it gets from outside.
#[derive(Clone, Debug)]
pub(crate) struct RuleQuery {
    query: Query,
    prebound: Prebound,
    /// The rule that its new blank nodes belong to.
    owner: usize,
    /// The condition with the nodes that it runs for. `None` if it runs once, for the graph.
    pub starts: Option<usize>,
}
impl RuleQuery {
    /// Read the `sh:construct` of a rule or template. `None` if it is no `CONSTRUCT`.
    pub(super) fn read(
        owner: Values<'_>,
        prefixes: &Declarations<'_>,
        arguments: &Arguments,
        has_focus_node: bool,
    ) -> Result<Option<Self>, ShapeError> {
        let error = |problem| owner.error(v::CONSTRUCT, problem);
        let text = owner.string(v::CONSTRUCT)?.unwrap_or_default();
        let constants = arguments.values.iter().map(|(variable, value)| {
            let value = match value {
                BoundValue::Iri(iri) => Term::Iri(iri.clone()),
                BoundValue::Literal(literal) => Term::Literal(literal.clone()),
            };
            (variable.clone(), value)
        });
        let prebound = Prebound {
            columns: has_focus_node.then(Target::node).into_iter().collect(),
            constants: constants.collect(),
            unbound: arguments.missing.clone(),
            ..Prebound::default()
        };
        let prefixes = prefixes.of(owner)?;
        let prefixes = prefixes.iter().map(|(name, iri)| (*name, iri));
        let query = Query::read(text, &ParseOptions::default(), prefixes, &prebound);
        let query = query.map_err(|found| error(ShapeProblem::Constraint(Box::new(found))))?;
        if !matches!(query.form, QueryForm::Construct(_)) {
            return Ok(None);
        }
        let read = Self {
            query,
            prebound,
            owner: 0,
            starts: None,
        };
        let prepared = read.prepared();
        prepared.map_err(|refused| error(ShapeProblem::UnsupportedQuery(refused.to_string())))?;
        Ok(Some(read))
    }
    /// The same for a rule with a number, and the nodes of a condition.
    pub(super) fn of(&self, owner: usize, starts: Option<usize>) -> Self {
        Self {
            owner,
            starts,
            ..self.clone()
        }
    }
    pub fn prepared(&self) -> Result<PreparedQuery, UnsupportedQuery> {
        PreparedQuery::of_rule(&self.query, &self.prebound, self.owner)
    }
    /// The variables of its template that neither the query nor anything outside gives a value.
    pub(super) fn without_value(&self) -> BTreeSet<&Variable> {
        let known = self.query.scope().unwrap_or_default();
        // bounded: written out in the query.
        let mut missing = BTreeSet::new();
        for triple in self.template() {
            triple.visit_variables(&mut |variable| {
                if !known.contains(variable) && !self.prebound.has(variable) {
                    missing.insert(variable);
                }
            });
        }
        missing
    }
    fn template(&self) -> &[TriplePattern] {
        match &self.query.form {
            QueryForm::Construct(template) => template,
            QueryForm::Ask | QueryForm::Select => &[],
        }
    }
    /// For each triple of the template, which of its terms are other ones for each solution. A
    /// triple without one counts its subject.
    pub fn open(&self) -> impl Iterator<Item = [bool; 3]> {
        self.template().iter().map(|triple| {
            let predicate = matches!(triple.predicate, PredicatePattern::Variable(_));
            let [subject, object] =
                [&triple.subject, &triple.object].map(|term| term.ground().is_none());
            [subject || !predicate && !object, predicate, object]
        })
    }
    /// A rule for each triple of the template. What the template says itself stays in it, so
    /// everybody sees what the rule can conclude.
    pub(super) fn rules(&self, number: usize, name: Option<&Iri<String>>) -> Vec<Rule> {
        let triples = self.template().iter().zip(self.open()).enumerate();
        let rules = triples.map(|(place, (triple, open))| {
            let names = ["subject", "predicate", "object"];
            let variable = |at: usize| Variable::new(names[at].to_owned());
            let term = |at: usize, term: &TermPattern| match open[at] {
                true => TermPattern::Variable(variable(at)),
                false => term.clone(),
            };
            let constructed = Element::Constructed(Constructed {
                query: number,
                triple: place,
                variables: [0, 1, 2].map(|at| open[at].then(|| variable(at))),
            });
            Rule {
                position: self.query.select.position,
                source: None,
                name: name.cloned(),
                head: vec![TriplePattern {
                    subject: term(0, &triple.subject),
                    predicate: match open[1] {
                        true => PredicatePattern::Variable(variable(1)),
                        false => triple.predicate.clone(),
                    },
                    object: term(2, &triple.object),
                }],
                graph: MatchedGraph::Everything,
                body: vec![constructed.here()],
            }
        });
        rules.collect()
    }
}
