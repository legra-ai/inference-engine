//! What `sh:deactivated` takes out of use for some focus nodes only.
//!
//! A shape or constraint is then ignored for such a node, as if the node conformed to it.
use super::{
    calculated::Pairs, expressions::PlannedNodes, failure::Cause, output::Rows, pass::Pass,
    shape_use::ShapeUse,
};
use crate::{
    engine::store::{paths::PairSession, tasks::Tasks},
    shacl::{EvaluationFailure, PartName, Switched, vocabulary as v},
};
use std::{io, sync::Arc};

/// The focus nodes that shapes of a layer, or parts of these, are not used for.
#[derive(Clone, Default)]
pub(super) struct Exempt {
    /// The use of the shape, and the node.
    pub nodes: Option<Rows<2>>,
    /// The use of the shape, the node, and the number of the part.
    pub parts: Option<Rows<3>>,
}
impl Switched {
    /// The number of a part of a shape. The shape itself has none.
    const fn part(self) -> Option<u64> {
        match self {
            Self::Shape => None,
            Self::Constraint(place) => Some(2 * place as u64),
            Self::Property(place) => Some(2 * place as u64 + 1),
        }
    }
    /// The part with this number.
    pub const fn from_part(number: u64) -> Self {
        let place = (number / 2) as usize;
        if number.is_multiple_of(2) {
            Self::Constraint(place)
        } else {
            Self::Property(place)
        }
    }
}
impl Pass {
    /// Find out what is not used for the focus nodes of a layer.
    pub async fn exempt(self: &Arc<Self>, layer: usize, nodes: &Rows<3>) -> io::Result<Exempt> {
        let unmet = self.unmet(layer, nodes).await?;
        let shapes = self.plan.layers[layer].iter().copied().filter(|shape| {
            let number = shape.number();
            let planned = self.plan.calculated.get(&shape.place());
            planned.is_some_and(|planned| !planned.switches.is_empty())
                && nodes.estimate([number, 0, 0]..[number + 1, 0, 0]) > 0
        });
        // bounded: by the shapes.
        let shapes: Vec<_> = shapes.collect();
        if shapes.is_empty() {
            return Ok(Exempt {
                nodes: unmet,
                parts: None,
            });
        }
        let (mut all, mut parts) = (self.env.sort_few(), self.env.sort_few());
        if let Some(unmet) = &unmet {
            all.push_run(unmet.clone());
        }
        let shapes = shapes.into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), shapes, |shape| {
            self.clone().switch(shape, nodes.clone(), unmet.clone())
        });
        while let Some((own, others)) = tasks.next().await? {
            all.push_run(own);
            parts.push_run(others);
        }
        Ok(Exempt {
            nodes: Some(all.finish().await?),
            parts: Some(parts.finish().await?),
        })
    }
    /// The rows of [`Exempt`] for one shape.
    async fn switch(
        self: Arc<Self>,
        shape: ShapeUse,
        nodes: Rows<3>,
        unmet: Option<Rows<2>>,
    ) -> io::Result<(Rows<2>, Rows<3>)> {
        let switches = &self.plan.calculated[&shape.place()].switches;
        let mut used = self.used_for(shape, &nodes, unmet).await?;
        let (mut own, mut parts) = (self.env.sort_few(), self.env.sort_few());
        // That of the shape comes first. Nobody asks for the others where it is out of use.
        for (switched, planned) in switches {
            let [on, off] = self.divided(shape, planned, &used).await?;
            let mut rows = off.cursor();
            while let Some(rows) = rows.next().await? {
                let nodes = rows.iter().map(|[node, _]| *node);
                // bounded: one block of rows.
                if let Some(part) = switched.part() {
                    let rows = nodes.map(|node| [shape.number(), node, part]);
                    parts.extend(&rows.collect::<Vec<_>>()).await?;
                } else {
                    let rows = nodes.map(|node| [shape.number(), node]);
                    own.extend(&rows.collect::<Vec<_>>()).await?;
                }
            }
            if *switched == Switched::Shape {
                used = on;
            }
        }
        Ok((own.finish().await?, parts.finish().await?))
    }
    /// The focus nodes for which an expression gives `false`, and those for which it gives `true`.
    async fn divided(
        &self,
        shape: ShapeUse,
        planned: &PlannedNodes,
        used: &Pairs,
    ) -> io::Result<[Pairs; 2]> {
        let mut given: PairSession = self.env.sort_few();
        self.evaluate(shape.place(), planned, used, &mut given)
            .await?;
        let given = given.finish().await?;
        let mut given = given.cursor();
        let mut sessions: [PairSession; 2] = [self.env.sort_few(), self.env.sort_few()];
        let mut rows = used.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut found = [Vec::new(), Vec::new()];
            for [node, _] in rows {
                // bounded: two, which are too many.
                let mut results = Vec::new();
                while results.len() < 2
                    && let Some(rows) = given.seek(&[*node, 0]).await?
                    && rows[0][0] == *node
                {
                    results.push(rows[0][1]);
                    given.consume(1);
                }
                let is_off = match results[..] {
                    [only] => self.plan.truth.get(&only),
                    _ => None,
                };
                let Some(is_off) = is_off else {
                    let cause = Cause::Expression {
                        property: v::DEACTIVATED,
                        part: PartName::Known(v::DEACTIVATED),
                        failure: EvaluationFailure::NoTruthValue,
                    };
                    return Err(self.failure(shape.place(), cause, *node).await);
                };
                found[usize::from(*is_off)].push([*node; 2]);
            }
            for (session, found) in sessions.iter_mut().zip(&found) {
                session.extend(found).await?;
            }
        }
        let [on, off] = sessions;
        Ok([on.finish().await?, off.finish().await?])
    }
}
