//! The queries of a constraint, ready to run.
use super::{expressions::PlannedNodes, only_true::PlannedList};
use crate::{
    engine::store::solutions::PreparedQuery,
    shacl::{QueryBody, QueryConstraint, vocabulary as v},
};
use rdf_structural_model::Term;
use std::io;

/// What runs for a constraint.
#[derive(Debug)]
pub(super) enum Prepared {
    Query(Box<PreparedQuery>),
    Expression(PlannedList),
    NodeShapes(PlannedNodes),
}
impl Prepared {
    pub fn new(constraint: &QueryConstraint) -> io::Result<Self> {
        match &constraint.body {
            QueryBody::Solutions(query) | QueryBody::Values(query) => {
                let query = PreparedQuery::new(query, &constraint.prebound);
                Ok(Self::Query(Box::new(query.map_err(io::Error::other)?)))
            }
            QueryBody::Expression(list) => PlannedList::new(list).map(Self::Expression),
            QueryBody::NodeShapes(nodes) => {
                PlannedNodes::new(v::NODE_BY_EXPRESSION, nodes).map(Self::NodeShapes)
            }
        }
    }
    /// The place of a variable among the columns of the solutions.
    pub fn column(&self, name: &str) -> Option<usize> {
        let Self::Query(query) = self else {
            return None;
        };
        let mut variables = query.variables();
        let place = variables.position(|variable| variable.name() == name)?;
        Some(place + 1)
    }
    /// The terms that its patterns name.
    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        // bounded: by the size of one expression.
        let queries = match self {
            Self::Query(query) => vec![&**query],
            Self::Expression(list) => list.queries().collect(),
            Self::NodeShapes(nodes) => nodes.queries().collect(),
        };
        queries.into_iter().flat_map(PreparedQuery::terms)
    }
}
