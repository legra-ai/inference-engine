//! The nodes that shapes are for.
use super::{
    Target,
    instances::Instances,
    output::{FocusRow, Found},
    pass::Pass,
};
use crate::engine::id::Id;
use crate::engine::store::{
    key::{Key, KeyRange, Order},
    run::Copied,
};
use std::io;

impl Pass {
    /// Give every shape the focus nodes of its targets.
    pub async fn aim(&self, instances: &Instances) -> io::Result<()> {
        let mut found = Found::new(self.graph);
        for (index, shape) in self.plan.shapes.iter().enumerate() {
            if !self.is_wanted(index) {
                continue;
            }
            for target in &shape.targets {
                let row = |node| (shape.layer, [index as u64, node, 0]);
                match *target {
                    Target::Node(node) => found.focus.push(row(node.number())),
                    Target::Class(set) => {
                        let set = u64::from(set);
                        let mut members = instances.0.range([set, 0]..[set + 1, 0]);
                        while let Some(members) = members.next().await? {
                            found
                                .focus
                                .extend(members.iter().map(|[_, node]| row(*node)));
                            found.hand_over(&self.output).await?;
                        }
                    }
                    Target::SubjectsOf(property) => {
                        self.ends(property.number(), Order::Pso, &mut found, row)
                            .await?;
                    }
                    Target::ObjectsOf(property) => {
                        self.ends(property.number(), Order::Pos, &mut found, row)
                            .await?;
                    }
                }
                found.hand_over(&self.output).await?;
            }
        }
        self.follow_links(&mut found).await?;
        found.finish(&self.output).await
    }
    fn is_wanted(&self, shape: usize) -> bool {
        let only = self.only.as_ref();
        only.is_none_or(|only| only.contains(&shape))
    }
    /// Nodes of the data can name shapes themselves, with `sh:shape`.
    async fn follow_links(&self, found: &mut Found) -> io::Result<()> {
        let Some(link) = self.plan.link else {
            return Ok(());
        };
        let range = KeyRange::prefix(&[link.number()]);
        for run in &self.runs {
            let mut rows = run.keys.range(range);
            while let Some(keys) = rows.next().await? {
                for [_, shape, node] in keys.iter().map(|key| key.fields()) {
                    let named = self.plan.names.get(&Id::from_number(shape));
                    for index in named.into_iter().flatten() {
                        if self.is_wanted(*index) {
                            let layer = self.plan.shapes[*index].layer;
                            found.focus.push((layer, [*index as u64, node, 0]));
                        }
                    }
                }
                found.hand_over(&self.output).await?;
            }
        }
        Ok(())
    }
    /// The terms that come right after the property in an order.
    async fn ends(
        &self,
        property: u64,
        order: Order,
        found: &mut Found,
        row: impl Fn(u64) -> (usize, FocusRow),
    ) -> io::Result<()> {
        let range = KeyRange::prefix(&[property]);
        let copied = Copied {
            order,
            predicate: (order != Order::Pos).then_some(property),
        };
        for run in &self.runs {
            if run.keys.estimate(range) == 0 {
                continue;
            }
            let mut last = 0;
            let mut rows = run.ordered(&self.env, copied).await?.range(range);
            while let Some(keys) = rows.next().await? {
                for node in keys.iter().map(|key: &Key| key.fields()[1]) {
                    if std::mem::replace(&mut last, node) != node {
                        found.focus.push(row(node));
                    }
                }
                found.hand_over(&self.output).await?;
            }
        }
        Ok(())
    }
}
