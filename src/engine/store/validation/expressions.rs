//! Node expressions of shapes that are ready to run, and what they give.
use super::{calculated::Pairs, failure::Cause, pass::Pass, places::Places};
use crate::{
    engine::{
        id::Id,
        store::{
            paths::PairSession,
            solutions::{PreparedQuery, Solutions, Starts, Statements},
        },
    },
    shacl::{
        CalculatedNodes, EvaluationFailure, FailureQuery, PartName, Shape, Switched,
        vocabulary as v,
    },
    sparql_syntax::query::Prebound,
};
use rdf_structural_model::Term;
use std::io;

/// An expression that is ready to run.
#[derive(Debug)]
pub(super) struct PlannedNodes {
    /// The property of the shape that has it.
    pub property: &'static str,
    // bounded: by the size of one expression, as the other one.
    nodes: Vec<PreparedQuery>,
    failures: Vec<PlannedFailure>,
}
/// A way in which an expression can fail.
#[derive(Debug)]
pub(super) struct PlannedFailure {
    pub query: PreparedQuery,
    part: PartName,
    failure: EvaluationFailure,
}
impl PlannedFailure {
    pub fn new(one: &FailureQuery, prebound: &Prebound) -> io::Result<Self> {
        Ok(Self {
            query: PreparedQuery::new(&one.query, prebound).map_err(io::Error::other)?,
            part: one.part.clone(),
            failure: one.failure,
        })
    }
    /// The place of the first start for which the expression fails.
    pub async fn first(&self, statements: &Statements, starts: Starts) -> io::Result<Option<u64>> {
        let failing = Solutions::answered(&self.query, statements, starts).await?;
        let mut failing = failing.read();
        let rows = failing.next().await?;
        Ok(rows.and_then(|mut rows| Some(rows.next()?[0])))
    }
    /// `property` is the one of the shape that has the expression.
    pub fn cause(&self, property: &'static str) -> Cause {
        Cause::Expression {
            property,
            part: self.part.clone(),
            failure: self.failure,
        }
    }
}
impl PlannedNodes {
    pub fn new(property: &'static str, nodes: &CalculatedNodes) -> io::Result<Self> {
        let prebound = CalculatedNodes::prebound();
        let prepare = |query| PreparedQuery::new(query, &prebound).map_err(io::Error::other);
        let failures = nodes.failures.iter();
        let failures = failures.map(|one| PlannedFailure::new(one, &prebound));
        Ok(Self {
            property,
            failures: failures.collect::<Result<_, _>>()?,
            nodes: nodes.nodes.iter().map(prepare).collect::<Result<_, _>>()?,
        })
    }
    pub fn queries(&self) -> impl Iterator<Item = &PreparedQuery> {
        let failures = self.failures.iter().map(|one| &one.query);
        self.nodes.iter().chain(failures)
    }
}
/// The expressions of one shape.
#[derive(Debug)]
pub(super) struct PlannedExpressions {
    pub always: Option<PlannedNodes>,
    pub otherwise: Option<PlannedNodes>,
    /// The shape itself, which is the focus node of `targets`.
    pub shape: Option<Id>,
    // bounded: by the statements of the shape, as the other one.
    pub targets: Vec<PlannedNodes>,
    pub switches: Vec<(Switched, PlannedNodes)>,
}
impl PlannedExpressions {
    /// `None` for a shape that calculates nothing.
    pub fn of(shape: &Shape, id: Option<Id>) -> io::Result<Option<Self>> {
        let Some(all) = shape.calculated() else {
            return Ok(None);
        };
        let one = |property, nodes: &Option<CalculatedNodes>| {
            let nodes = nodes.as_ref();
            nodes
                .map(|nodes| PlannedNodes::new(property, nodes))
                .transpose()
        };
        let [always, otherwise] = v::DERIVED;
        let targets = all.targets.iter();
        let targets = targets.map(|nodes| PlannedNodes::new(v::TARGET_NODE, nodes));
        let switches = all.switches.iter().map(|(switched, nodes)| {
            Ok::<_, io::Error>((*switched, PlannedNodes::new(v::DEACTIVATED, nodes)?))
        });
        Ok(Some(Self {
            always: one(always, &all.always)?,
            otherwise: one(otherwise, &all.otherwise)?,
            shape: id,
            targets: targets.collect::<Result<_, _>>()?,
            switches: switches.collect::<Result<_, _>>()?,
        }))
    }
    pub const fn has_values(&self) -> bool {
        self.always.is_some() || self.otherwise.is_some()
    }
    /// The terms that the expressions name.
    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        let all = self.always.iter().chain(&self.otherwise);
        let all = all.chain(&self.targets);
        let all = all.chain(self.switches.iter().map(|(_, nodes)| nodes));
        let queries = all.flat_map(PlannedNodes::queries);
        queries.flat_map(PreparedQuery::terms)
    }
}
impl Pass {
    /// Collect what an expression gives for some focus nodes.
    pub async fn evaluate(
        &self,
        shape: usize,
        planned: &PlannedNodes,
        nodes: &Pairs,
        found: &mut PairSession,
    ) -> io::Result<()> {
        if nodes.is_empty() {
            return Ok(());
        }
        let statements = self.statements.as_ref();
        let statements = statements.ok_or_else(|| io::Error::other("no query was expected"))?;
        for failure in &planned.failures {
            let starts = Self::starts(statements, nodes).await?;
            if let Some(place) = failure.first(statements, starts).await? {
                let [node, _] = Self::node_at(&mut Places::new(nodes.cursor()), place).await?;
                let cause = failure.cause(planned.property);
                return Err(self.failure(shape, cause, node).await);
            }
        }
        for query in &planned.nodes {
            let starts = Self::starts(statements, nodes).await?;
            let results = Solutions::of(query, statements, starts).await?;
            let mut results = results.read();
            let mut places = Places::new(nodes.cursor());
            while let Some(rows) = results.next().await? {
                // bounded: one block of rows, copied since others are read in between.
                let rows: Vec<_> = rows.map(|row| [row[0], row[1]]).collect();
                let mut pairs = Vec::with_capacity(rows.len());
                // No term has the number 0.
                for [place, value] in rows.into_iter().filter(|[_, value]| *value != 0) {
                    let [node, _] = Self::node_at(&mut places, place).await?;
                    pairs.push([node, value]);
                }
                found.extend(&pairs).await?;
            }
        }
        Ok(())
    }
    async fn node_at(places: &mut Places<2>, place: u64) -> io::Result<[u64; 2]> {
        let node = places.at(place).await?;
        node.ok_or_else(|| io::Error::other("a solution belongs to no node"))
    }
    async fn starts(statements: &Statements, nodes: &Pairs) -> io::Result<Starts> {
        let mut starts = statements.starts(1);
        let mut rows = nodes.cursor();
        while let Some(rows) = rows.next().await? {
            for [node, _] in rows {
                starts.push(&[Id::from_number(*node)]).await?;
            }
        }
        Ok(starts)
    }
}
