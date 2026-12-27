//! Node expressions of shapes that are ready to run, and what they give.
use super::{calculated::Pairs, failure::Cause, pass::Pass, queries::Places};
use crate::{
    engine::{
        id::Id,
        store::{
            paths::PairSession,
            solutions::{PreparedQuery, Solutions, Starts, Statements},
        },
    },
    shacl::{CalculatedNodes, EvaluationFailure, Shape, Switched, vocabulary as v},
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
    failures: Vec<(PreparedQuery, &'static str, EvaluationFailure)>,
}
impl PlannedNodes {
    fn new(property: &'static str, nodes: &CalculatedNodes) -> io::Result<Self> {
        let prebound = CalculatedNodes::prebound();
        let prepare = |query| PreparedQuery::new(query, &prebound).map_err(io::Error::other);
        let failures = nodes.failures.iter();
        let failures = failures
            .map(|one| Ok::<_, io::Error>((prepare(&one.query)?, one.property, one.failure)));
        Ok(Self {
            property,
            failures: failures.collect::<Result<_, _>>()?,
            nodes: nodes.nodes.iter().map(prepare).collect::<Result<_, _>>()?,
        })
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
        let queries = all.flat_map(|planned| {
            let failures = planned.failures.iter().map(|(query, ..)| query);
            planned.nodes.iter().chain(failures)
        });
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
        for (query, part, failure) in &planned.failures {
            let starts = Self::starts(statements, nodes).await?;
            let failing = Solutions::answered(query, statements, starts).await?;
            let mut failing = failing.read();
            let first = failing
                .next()
                .await?
                .and_then(|mut rows| Some(rows.next()?[0]));
            if let Some(place) = first {
                let [node, _] = Self::node_at(&mut Places::new(nodes.cursor()), place).await?;
                let cause = Cause::Expression {
                    property: planned.property,
                    part,
                    failure: *failure,
                };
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
