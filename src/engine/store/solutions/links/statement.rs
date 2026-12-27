use super::{
    super::{
        bag::{Bag, Source},
        evaluation::Evaluation,
        frame::Frame,
        plan::Node,
        rows::RowSession,
        slot::{Slot, Slots},
    },
    sequence::{Looked, Position},
};
use crate::engine::{
    id::Id,
    store::{key::Order, paths::Lookup},
};
use std::io;

impl Evaluation {
    /// Combine each solution with the statements that fit a triple pattern.
    pub(super) async fn statements(
        &self,
        frame: &Frame,
        rows: &Bag,
        nodes: [Node; 3],
        needed: &Slots,
        first: &[Slot],
    ) -> io::Result<Bag> {
        let bound = rows.slots();
        let nodes = nodes.map(|node| self.position(frame, node, &bound));
        let looked = Looked::of(nodes);
        let sorted = looked.columns();
        let rows = rows.sorted(&self.env, &sorted).await?;

        // Where a variable that stands twice in the pattern has its first value.
        let open = |place: usize| match nodes[place] {
            Position::Open(slot) => Some(slot),
            _ => None,
        };
        let twice = |place: usize| {
            let before = (0..place).find(|other| open(*other) == open(place));
            open(place).and(before).map(|other| (other, place))
        };
        // bounded: three positions.
        let same: Vec<_> = (1..3).filter_map(twice).collect();
        let all = rows.columns.iter().copied().chain((0..3).filter_map(open));
        let wanted = |slot| slot == Slot::Start || slot == Slot::Row || needed.contains(&slot);
        let columns = Bag::arranged(all, wanted, first);
        let sources: Vec<_> = columns
            .iter()
            .map(|slot| match rows.place(*slot) {
                Some(place) => Source::Left(place),
                None => (0..3)
                    .find(|place| open(*place) == Some(*slot))
                    .map_or(Source::Value(0), Source::Right),
            })
            .collect();
        let known = looked.known().iter().map(|field| match field {
            Position::Value(value) => Source::Value(*value),
            Position::Bound(slot) => rows.place(*slot).map_or(Source::Value(0), Source::Left),
            Position::Open(_) => Source::Value(0),
        });
        let known: Vec<_> = known.collect();
        let predicate = match nodes[1] {
            Position::Value(value) if matches!(looked.order, Order::Pos | Order::Pso) => {
                Some(value)
            }
            _ => None,
        };
        let mut lookup = Lookup::open(&self.env, &self.runs, looked.order, predicate).await?;
        let mut session = RowSession::new(&self.env, columns.len());
        // bounded: one block of rows, and the fields of one row.
        let (mut found, mut fields, mut last) = (Vec::new(), Vec::new(), None);
        let mut blocks = rows.rows.cursor();
        while let Some(block) = blocks.next().await? {
            for (key, group) in block.groups(sorted.len()) {
                let Some(row) = group.rows().next() else {
                    continue;
                };
                fields.clear();
                fields.extend(known.iter().map(|source| source.alone(row)));
                // The rows of a key can go on in the next block.
                if last.as_deref() == Some(key) {
                    lookup.find_again(&fields);
                } else {
                    lookup.find(&fields);
                    last = Some(key.to_vec());
                }
                while lookup.next(&mut found).await? {
                    for triple in &found {
                        if !same.iter().all(|(a, b)| triple[*a] == triple[*b]) {
                            continue;
                        }
                        let triple = triple.map(Id::number);
                        for row in group.rows() {
                            session.push(sources.iter().map(|source| source.of(row, &triple)));
                        }
                        session.settle().await?;
                    }
                }
            }
        }
        let mut bag = Bag::finish(session, columns).await?;
        bag.certain.extend(&rows.certain);
        Ok(bag)
    }
}
