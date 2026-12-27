//! The values that shapes calculate with `sh:values` and `sh:defaultValue`.
//!
//! Before a layer is checked, each expression runs once for all focus nodes of its shape. What
//! it gives, and the data does not have, is then read after the values of the data.
use super::{failure::Cause, output::Rows, pass::Pass, queries::Places, shape_use::ShapeUse};
use crate::{
    engine::{
        id::Id,
        store::{
            paths::{PairSession, Values},
            solutions::{PreparedQuery, Solutions, Starts, Statements},
            tasks::Tasks,
        },
    },
    shacl::{CalculatedNodes, EvaluationFailure, Shape},
};
use rdf_structural_model::Term;
use std::{collections::HashMap, io, sync::Arc};

/// The focus nodes of a shape and their calculated values.
type Pairs = Rows<2>;
/// The calculated values of the shapes of one layer.
// bounded: by the shapes. The rows are on disk if they do not fit.
pub(super) type Added = HashMap<u64, Pairs>;

/// An expression that is ready to run.
#[derive(Debug)]
struct PlannedNodes {
    /// The property of the shape that has it.
    property: &'static str,
    // bounded: by the size of one expression, as the other one.
    nodes: Vec<PreparedQuery>,
    failures: Vec<(PreparedQuery, &'static str, EvaluationFailure)>,
}
/// The expressions of one shape.
#[derive(Debug)]
pub(super) struct PlannedValues {
    always: Option<PlannedNodes>,
    otherwise: Option<PlannedNodes>,
}
impl PlannedValues {
    /// `None` for a shape that calculates nothing.
    pub fn of(shape: &Shape) -> io::Result<Option<Self>> {
        let Some(values) = shape.calculated() else {
            return Ok(None);
        };
        let prebound = CalculatedNodes::prebound();
        let prepare = |query| PreparedQuery::new(query, &prebound).map_err(io::Error::other);
        let mut both = [&values.always, &values.otherwise].map(|_| None);
        for (property, nodes) in values.all() {
            let failures = nodes.failures.iter();
            let failures = failures
                .map(|one| Ok::<_, io::Error>((prepare(&one.query)?, one.property, one.failure)));
            let planned = PlannedNodes {
                property,
                failures: failures.collect::<Result<_, _>>()?,
                nodes: nodes.nodes.iter().map(prepare).collect::<Result<_, _>>()?,
            };
            let is_default = values
                .otherwise
                .as_ref()
                .is_some_and(|d| std::ptr::eq(d, nodes));
            both[usize::from(is_default)] = Some(planned);
        }
        let [always, otherwise] = both;
        Ok(Some(Self { always, otherwise }))
    }
    /// The terms that the expressions name.
    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        let both = self.always.iter().chain(&self.otherwise);
        let queries = both.flat_map(|planned| {
            let failures = planned.failures.iter().map(|(query, ..)| query);
            planned.nodes.iter().chain(failures)
        });
        queries.flat_map(PreparedQuery::terms)
    }
}
impl Pass {
    /// Calculate the values that the shapes of a layer add for their focus nodes.
    pub async fn calculate(
        self: &Arc<Self>,
        layer: usize,
        nodes: &Rows<3>,
        unmet: Option<&Rows<2>>,
    ) -> io::Result<Added> {
        let shapes = self.plan.layers[layer].iter().copied();
        let shapes = shapes.filter(|shape| {
            let number = shape.number();
            let is_used = || nodes.estimate([number, 0, 0]..[number + 1, 0, 0]) > 0;
            self.plan.calculated.contains_key(&shape.place()) && is_used()
        });
        // bounded: by the shapes.
        let shapes = shapes.collect::<Vec<_>>().into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), shapes, |shape| {
            self.clone()
                .calculate_for(shape, nodes.clone(), unmet.cloned())
        });
        let mut added = Added::new();
        while let Some((shape, values)) = tasks.next().await? {
            added.insert(shape.number(), values);
        }
        Ok(added)
    }
    async fn calculate_for(
        self: Arc<Self>,
        shape: ShapeUse,
        nodes: Rows<3>,
        unmet: Option<Rows<2>>,
    ) -> io::Result<(ShapeUse, Pairs)> {
        let planned = &self.plan.calculated[&shape.place()];
        let nodes = self.used_for(shape, &nodes, unmet).await?;
        let mut calculated: PairSession = self.env.sort_few();
        if let Some(always) = &planned.always {
            self.evaluate(shape, always, &nodes, &mut calculated)
                .await?;
        }
        let calculated = calculated.finish().await?;
        // The nodes that have calculated values, those of the data for them, and the nodes
        // without any value.
        let mut stated: PairSession = self.env.sort_few();
        let mut missing: PairSession = self.env.sort_few();
        let path = &self.plan.shape(shape).path;
        let mut values = Values::open(&self.env, &self.runs, path, None).await?;
        let mut with_some = calculated.cursor();
        let mut rows = nodes.cursor();
        // bounded: one block of rows.
        let mut read = Vec::new();
        while let Some(rows) = rows.next().await? {
            for [node, _] in rows {
                let next = with_some.seek(&[*node, 0]).await?;
                let has_some = next.is_some_and(|rows| rows[0][0] == *node);
                if !has_some && planned.otherwise.is_none() {
                    continue;
                }
                values.find(*node);
                let mut is_missing = !has_some;
                while values.next(&mut read).await? {
                    is_missing = false;
                    if !has_some {
                        break;
                    }
                    // bounded: one block of rows.
                    let pairs: Vec<_> = read.iter().map(|value| [*node, *value]).collect();
                    stated.extend(&pairs).await?;
                }
                if is_missing {
                    missing.extend(&[[*node; 2]]).await?;
                }
            }
        }
        let mut all: PairSession = self.env.sort_few().without(stated.finish().await?);
        if let Some(otherwise) = &planned.otherwise {
            let missing = missing.finish().await?;
            self.evaluate(shape, otherwise, &missing, &mut all).await?;
        }
        let mut rows = calculated.cursor();
        while let Some(rows) = rows.next().await? {
            all.extend(rows).await?;
        }
        Ok((shape, all.finish().await?))
    }
    /// The focus nodes that a shape is used for, each twice.
    async fn used_for(
        &self,
        shape: ShapeUse,
        nodes: &Rows<3>,
        unmet: Option<Rows<2>>,
    ) -> io::Result<Pairs> {
        let number = shape.number();
        let mut used: PairSession = self.env.sort_few();
        let mut unmet = unmet.as_ref().map(Rows::cursor);
        let mut last = 0;
        let mut rows = nodes.range([number, 0, 0]..[number + 1, 0, 0]);
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut found = Vec::new();
            for [_, node, _] in rows {
                if std::mem::replace(&mut last, *node) == *node {
                    continue;
                }
                if let Some(unmet) = &mut unmet {
                    let row = [number, *node];
                    if unmet.seek(&row).await?.is_some_and(|rows| rows[0] == row) {
                        continue;
                    }
                }
                found.push([*node; 2]);
            }
            used.extend(&found).await?;
        }
        Ok(used.finish().await?)
    }
    /// Collect what an expression gives for some focus nodes.
    async fn evaluate(
        &self,
        shape: ShapeUse,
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
                return Err(self.failure(shape.place(), cause, node).await);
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
