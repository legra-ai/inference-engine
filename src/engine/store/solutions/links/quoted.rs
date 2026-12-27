use super::{
    super::{
        bag::Bag,
        evaluation::Evaluation,
        frame::Frame,
        plan::Node,
        rows::RowSession,
        slot::{Slot, Slots},
    },
    sequence::Position,
};
use crate::engine::id::{Id, TermClass};
use sort_governor::ColumnSession;
use std::io;

impl Evaluation {
    /// What the triple terms of some solutions consist of, as far as it fits a pattern.
    pub(super) async fn quoted(
        &self,
        frame: &Frame,
        rows: &Bag,
        term: Slot,
        nodes: [Node; 3],
    ) -> io::Result<Bag> {
        let mut terms: ColumnSession<[u64; 1], 1, _> = self.env.sort_few();
        let place = rows.place(term).unwrap_or_default();
        let mut rows = rows.rows.cursor();
        while let Some(block) = rows.next().await? {
            let is_quoted = |term: &u64| Id::from_number(*term).class() == TermClass::Triple;
            let values = block.column(place).filter(is_quoted);
            // bounded: one block of rows.
            let values: Vec<_> = values.map(|value| [value]).collect();
            terms.extend(&values).await?;
        }
        // The parts are compared with the solutions when both are joined.
        let nodes = nodes.map(|node| self.position(frame, node, &Slots::new()));
        let mut columns = vec![term];
        for node in nodes {
            if let Position::Open(slot) = node
                && !columns.contains(&slot)
            {
                columns.push(slot);
            }
        }
        let mut session = RowSession::new(&self.env, columns.len());
        let mut terms = terms.finish().await?.cursor();
        while let Some(group) = self.lexicon().next_group(&mut terms).await? {
            let parts = self.calculator.parts_of(&group).await?;
            for (term, parts) in group.iter().zip(parts) {
                let values = parts.map(Id::number);
                let value = |slot: Slot| {
                    let mut all = nodes.iter().zip(values);
                    all.find(|(node, _)| **node == Position::Open(slot))
                        .map_or(term.number(), |(_, value)| value)
                };
                let fits = nodes.iter().zip(values).all(|(node, part)| match node {
                    Position::Value(value) => *value == part,
                    Position::Open(slot) => value(*slot) == part,
                    Position::Bound(_) => true,
                });
                if fits {
                    session.push(columns.iter().map(|slot| value(*slot)));
                }
            }
            session.settle().await?;
        }
        Bag::finish(session, columns).await
    }
}
