//! The nodes that shapes are for.
use super::{
    Target, failure::Cause, matching::Matching, output::Found, pass::Pass, shape_use::ShapeUse,
};
use crate::engine::{
    id::Id,
    store::{
        key::{Key, KeyRange, Order},
        paths::PairSession,
        run::{Copied, KeyCursor},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

/// What the target nodes of a shape are wanted for.
#[derive(Clone, Copy, Debug)]
pub(super) enum Aim {
    /// To check them.
    Check(ShapeUse),
    /// To compare them with each other, for the constraint with this number.
    Compare(u64),
}
/// The shapes whose target nodes are wanted, by their places.
#[derive(Debug, Default)]
pub(super) struct Aims(
    // bounded: by the statements of the shapes graph.
    BTreeMap<usize, Vec<Aim>>,
);
impl Aims {
    pub fn add(&mut self, place: usize, aim: Aim) {
        self.0.entry(place).or_default().push(aim);
    }
}
impl Pass {
    /// Find the nodes of the targets of some shapes.
    pub async fn aim(self: &Arc<Self>, aims: &Aims) -> io::Result<()> {
        let targets = aims
            .0
            .keys()
            .flat_map(|place| &self.plan.at(*place).targets);
        let matching = targets.filter_map(|target| match target {
            Target::Where(shape) => Some(*shape),
            _ => None,
        });
        let matching = self.matching(&matching.collect::<BTreeSet<_>>()).await?;
        let mut found = self.found();
        for (place, aims) in &aims.0 {
            for target in &self.plan.at(*place).targets {
                self.aim_at(*target, aims, &matching, &mut found).await?;
                found.hand_over(&self.output).await?;
            }
            self.aim_at_calculated(*place, aims, &mut found).await?;
        }
        self.follow_links(aims, &mut found).await?;
        found.finish(&self.output).await
    }
    /// The nodes that expressions give, each with the shape as its focus node.
    async fn aim_at_calculated(
        &self,
        shape: usize,
        aims: &[Aim],
        found: &mut Found<'_>,
    ) -> io::Result<()> {
        let Some(planned) = self.plan.calculated.get(&shape) else {
            return Ok(());
        };
        if planned.targets.is_empty() {
            return Ok(());
        }
        let own = planned.shape.map(Id::number);
        let own = own.ok_or_else(|| io::Error::other("a shape has no identifier"))?;
        let mut start: PairSession = self.env.sort_few();
        start.extend(&[[own; 2]]).await?;
        let start = start.finish().await?;
        let mut nodes: PairSession = self.env.sort_few();
        for target in &planned.targets {
            self.evaluate(shape, target, &start, &mut nodes).await?;
        }
        let nodes = nodes.finish().await?;
        let mut nodes = nodes.cursor();
        while let Some(nodes) = nodes.next().await? {
            nodes.iter().for_each(|[_, node]| found.aimed(aims, *node));
            found.hand_over(&self.output).await?;
        }
        Ok(())
    }
    async fn aim_at(
        &self,
        target: Target,
        aims: &[Aim],
        matching: &Matching,
        found: &mut Found<'_>,
    ) -> io::Result<()> {
        match target {
            Target::Node(node) => found.aimed(aims, node.number()),
            Target::Class(set) => {
                let set = u64::from(set);
                let mut members = self.instances.0.range([set, 0]..[set + 1, 0]);
                while let Some(members) = members.next().await? {
                    for [_, node] in members {
                        found.aimed(aims, *node);
                    }
                    found.hand_over(&self.output).await?;
                }
            }
            Target::Where(shape) => {
                let mut nodes = matching.of(shape);
                while let Some(nodes) = nodes.next().await? {
                    for [_, node] in nodes {
                        found.aimed(aims, *node);
                    }
                    found.hand_over(&self.output).await?;
                }
            }
            Target::SubjectsOf(property) => {
                let mut ends = Ends::of(self, property, Order::Pso);
                while ends.next(|node| found.aimed(aims, node)).await? {
                    found.hand_over(&self.output).await?;
                }
            }
            Target::ObjectsOf(property) => {
                let mut ends = Ends::of(self, property, Order::Pos);
                while ends.next(|node| found.aimed(aims, node)).await? {
                    found.hand_over(&self.output).await?;
                }
            }
        }
        Ok(())
    }
    /// Nodes of the data can name shapes themselves, with `sh:shape`.
    async fn follow_links(&self, aims: &Aims, found: &mut Found<'_>) -> io::Result<()> {
        let Some(link) = self.plan.link else {
            return Ok(());
        };
        let range = KeyRange::prefix(&[link.number()]);
        for run in &self.runs {
            let mut rows = run.keys.range(range);
            while let Some(keys) = rows.next().await? {
                for [_, shape, node] in keys.iter().map(|key| key.fields()) {
                    let named = self.plan.names.get(&Id::from_number(shape));
                    let named = named.into_iter().flatten();
                    let named = named.filter_map(|place| Some((*place, aims.0.get(place)?)));
                    for (place, aims) in named {
                        if self.plan.unusable.unsupported.contains(&place) {
                            return Err(self.failure(place, Cause::Unsupported, node).await);
                        }
                        found.aimed(aims, node);
                    }
                }
                found.hand_over(&self.output).await?;
            }
        }
        Ok(())
    }
}
impl Found<'_> {
    fn aimed(&mut self, aims: &[Aim], node: u64) {
        for aim in aims {
            match aim {
                Aim::Check(shape) => self.focus_on(*shape, node),
                Aim::Compare(number) => self.compared.push([*number, node]),
            }
        }
    }
}

/// Reads the terms that come right after a property in an order.
pub(super) struct Ends<'p> {
    pass: &'p Pass,
    range: KeyRange,
    copied: Copied,
    /// The run that is read next.
    place: usize,
    rows: Option<KeyCursor>,
    last: u64,
}
impl<'p> Ends<'p> {
    pub fn of(pass: &'p Pass, property: Id, order: Order) -> Self {
        let property = property.number();
        Self {
            pass,
            range: KeyRange::prefix(&[property]),
            copied: Copied {
                order,
                predicate: (order != Order::Pos).then_some(property),
            },
            place: 0,
            rows: None,
            last: 0,
        }
    }
    /// Read a block of them. The same one can come from several runs. `false` at the end.
    pub async fn next(&mut self, mut take: impl FnMut(u64)) -> io::Result<bool> {
        loop {
            if let Some(rows) = &mut self.rows
                && let Some(keys) = rows.next().await?
            {
                for node in keys.iter().map(|key: &Key| key.fields()[1]) {
                    if std::mem::replace(&mut self.last, node) != node {
                        take(node);
                    }
                }
                return Ok(true);
            }
            let Some(run) = self.pass.runs.get(self.place) else {
                return Ok(false);
            };
            self.place += 1;
            self.last = 0;
            self.rows = None;
            if run.keys.estimate(self.range) > 0 {
                let run = run.ordered(&self.pass.env, self.copied).await?;
                self.rows = Some(run.range(self.range));
            }
        }
    }
}
