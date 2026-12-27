//! The values that shapes calculate with `sh:values` and `sh:defaultValue`.
//!
//! Before a layer is checked, each expression runs once for all focus nodes of its shape. What
//! it gives, and the data does not have, is then read after the values of the data.
use super::{expressions::PlannedExpressions, output::Rows, pass::Pass, shape_use::ShapeUse};
use crate::engine::store::{
    paths::{PairSession, Values},
    tasks::Tasks,
};
use std::{collections::HashMap, io, sync::Arc};

/// The focus nodes of a shape and their calculated values.
pub(super) type Pairs = Rows<2>;
/// The calculated values of the shapes of one layer.
// bounded: by the shapes. The rows are on disk if they do not fit.
pub(super) type Added = HashMap<u64, Pairs>;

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
            let planned = self.plan.calculated.get(&shape.place());
            planned.is_some_and(PlannedExpressions::has_values) && is_used()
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
            self.evaluate(shape.place(), always, &nodes, &mut calculated)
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
            self.evaluate(shape.place(), otherwise, &missing, &mut all)
                .await?;
        }
        let mut rows = calculated.cursor();
        while let Some(rows) = rows.next().await? {
            all.extend(rows).await?;
        }
        Ok((shape, all.finish().await?))
    }
    /// The focus nodes that a shape is used for, each twice.
    pub async fn used_for(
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
}
