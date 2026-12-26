//! Whether nodes have the same values as others that their shape is for.
use super::{
    Check, Output,
    focus::{Aim, Aims},
    joined::Joined,
    output::Rows,
    pass::Pass,
};
use crate::engine::{
    id::Id,
    store::{Env, key::Order, tasks::Tasks},
};
use sort_governor::{ColumnCursor, ColumnSession};
use std::{io, sync::Arc};

/// The number of the constraint, a node, the place of a property among those of the constraint, and
/// a value.
type ValueRow = [u64; 4];
/// The number of the constraint, two parts of the hash of all values, and a target node with them.
type TargetRow = [u64; 4];
/// The same for a node that was asked about, and then the use of the shape, the focus node, and how
/// often.
type AskedRow = [u64; 7];
/// Nodes with their hashes.
struct Hashed {
    targets: ColumnSession<TargetRow, 4, Env>,
    asked: ColumnSession<AskedRow, 7, Env>,
}
/// The hash of all values of one node.
struct Values {
    node: [u64; 2],
    hasher: blake3::Hasher,
}
impl Values {
    fn hash(&self) -> [u64; 2] {
        let hash = self.hasher.finalize();
        let part = |from: usize| {
            let bytes = hash.as_bytes()[from..from + 8].iter();
            bytes.fold(0, |number, byte| number << 8 | u64::from(*byte))
        };
        [part(0), part(8)]
    }
}
impl Pass {
    /// Compare the nodes that shapes ask about with the target nodes of the shape.
    pub async fn compare_nodes(self: &Arc<Self>) -> io::Result<()> {
        let asked = Output::take(&self.output.unique).await?;
        if asked.is_empty() {
            return Ok(());
        }
        let mut aims = Aims::default();
        // bounded: by the constraints of the shapes, as is the other one.
        let mut wanted = Vec::new();
        for (number, (shape, _)) in self.plan.unique.iter().enumerate() {
            let number = number as u64;
            if asked.estimate([number, 0, 0, 0, 0]..[number + 1, 0, 0, 0, 0]) > 0 {
                aims.add(*shape, Aim::Compare(number));
                wanted.push(number);
            }
        }
        self.aim(&aims).await?;
        let targets = Output::take(&self.output.compared).await?;
        let mut nodes = self.env.sort_few();
        nodes.push_run(targets.clone());
        let mut rows = asked.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|[number, node, ..]| [*number, *node]);
            // bounded: one block of rows.
            nodes.extend(&rows.collect::<Vec<_>>()).await?;
        }
        let nodes = nodes.finish().await?;
        let values = self.values_of_nodes(&wanted, &nodes).await?;
        let Hashed {
            targets: first,
            asked: second,
        } = self.hash(&values, &targets, &asked).await?;
        self.find_equal(&first.finish().await?, &second.finish().await?)
            .await
    }
    /// All values of the properties that the constraints name.
    async fn values_of_nodes(
        self: &Arc<Self>,
        wanted: &[u64],
        nodes: &Rows<2>,
    ) -> io::Result<Rows<4>> {
        let parts = wanted.iter().flat_map(|number| {
            let (shape, place) = self.plan.unique[*number as usize];
            let properties = match &self.plan.at(shape).checks[place] {
                Check::Unique { properties, .. } => properties.as_slice(),
                _ => &[],
            };
            let properties = properties.iter().enumerate();
            properties.map(move |(index, property)| (*number, index as u64, *property))
        });
        // bounded: by the statements of the shapes graph.
        let parts = parts.collect::<Vec<_>>().into_iter();
        let mut all = self.env.sort_few();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |part| {
            self.clone().values_of_property(part, nodes.clone())
        });
        while let Some(values) = tasks.next().await? {
            all.push_run(values);
        }
        Ok(all.finish().await?)
    }
    async fn values_of_property(
        self: Arc<Self>,
        (number, index, property): (u64, u64, Id),
        nodes: Rows<2>,
    ) -> io::Result<Rows<4>> {
        let mut found: ColumnSession<ValueRow, 4, Env> = self.env.sort_few();
        let mut joined = Joined::open(&self.env, &self.runs, Order::Pso, property.number()).await?;
        // bounded: one block of rows, and `Output::TOGETHER`.
        let (mut read, mut waiting) = (Vec::new(), Vec::new());
        let mut nodes = nodes.range([number, 0]..[number + 1, 0]);
        while let Some(nodes) = nodes.next().await? {
            // A literal has no values, and only inferred tuples have one as their subject.
            let nodes = nodes.iter().map(|[_, node]| *node);
            for node in nodes.filter(|node| !Id::from_number(*node).class().is_literal()) {
                joined.find(node);
                while joined.next(&mut read).await? {
                    waiting.extend(read.iter().map(|value| [number, node, index, *value]));
                    if waiting.len() >= Output::TOGETHER {
                        found.extend(&waiting).await?;
                        waiting.clear();
                    }
                }
            }
        }
        found.extend(&waiting).await?;
        Ok(found.finish().await?)
    }
    /// Put a hash in the place of the values of each node. A node without any gets none.
    async fn hash(
        &self,
        values: &Rows<4>,
        targets: &Rows<2>,
        asked: &Rows<5>,
    ) -> io::Result<Hashed> {
        let mut hashed = Hashed {
            targets: self.env.sort_few(),
            asked: self.env.sort_few(),
        };
        let (mut targets, mut asked) = (targets.cursor(), asked.cursor());
        let mut last: Option<Values> = None;
        let mut rows = values.cursor();
        loop {
            // bounded: one block of rows, copied since the other cursors are read in between.
            let block = rows.next().await?.map(<[ValueRow]>::to_vec);
            let is_end = block.is_none();
            for [number, node, index, value] in block.into_iter().flatten() {
                let node = [number, node];
                if last.as_ref().is_none_or(|last| last.node != node) {
                    let next = Values {
                        node,
                        hasher: blake3::Hasher::new(),
                    };
                    if let Some(before) = last.replace(next) {
                        hashed.add(&before, &mut targets, &mut asked).await?;
                    }
                }
                if let Some(last) = &mut last {
                    last.hasher.update(&index.to_be_bytes());
                    last.hasher.update(&value.to_be_bytes());
                }
            }
            if is_end {
                if let Some(last) = last {
                    hashed.add(&last, &mut targets, &mut asked).await?;
                }
                return Ok(hashed);
            }
        }
    }
    /// A node is not alone if another target has the same hash.
    async fn find_equal(&self, targets: &Rows<4>, asked: &Rows<7>) -> io::Result<()> {
        let mut found = self.found();
        let mut targets = targets.cursor();
        let mut same = [0; 3];
        // The first two targets with this hash. One of them is another node than any other one.
        // bounded: two.
        let mut others: Vec<u64> = Vec::new();
        let mut rows = asked.cursor();
        while let Some(rows) = rows.next().await? {
            for [number, first, second, value, shape, focus, times] in rows {
                let hash = [*number, *first, *second];
                if same != hash || others.is_empty() {
                    same = hash;
                    others.clear();
                    while others.len() < 2
                        && let Some(rows) = targets.seek(&[*number, *first, *second, 0]).await?
                        && rows[0][..3] == hash
                    {
                        others.push(rows[0][3]);
                        targets.consume(1);
                    }
                }
                if others.iter().any(|other| other != value) {
                    let (_, place) = self.plan.unique[*number as usize];
                    let row = [*shape, place as u64, *focus, 0, 0, *value, *times];
                    found.refused.push(row);
                }
            }
            found.hand_over(&self.output).await?;
        }
        found.finish(&self.output).await
    }
}
impl Hashed {
    async fn add(
        &mut self,
        values: &Values,
        targets: &mut ColumnCursor<[u64; 2], 2, Env>,
        asked: &mut ColumnCursor<[u64; 5], 5, Env>,
    ) -> io::Result<()> {
        let [number, node] = values.node;
        let [first, second] = values.hash();
        let next = targets.seek(&values.node).await?;
        if next.is_some_and(|rows| rows[0] == values.node) {
            self.targets
                .extend(&[[number, first, second, node]])
                .await?;
        }
        while let Some(rows) = asked.seek(&[number, node, 0, 0, 0]).await? {
            let count = rows.partition_point(|row| row[..2] == values.node);
            if count == 0 {
                break;
            }
            let rows = rows[..count].iter();
            let rows = rows.map(|[_, _, shape, focus, times]| {
                [number, first, second, node, *shape, *focus, *times]
            });
            // bounded: one block of rows.
            self.asked.extend(&rows.collect::<Vec<_>>()).await?;
            asked.consume(count);
        }
        Ok(())
    }
}
