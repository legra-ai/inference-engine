//! The places of terms in the [order](TermOrder) of all terms.
//!
//! Identifiers say nothing about the order of terms, and the texts of all of them do not fit into
//! memory. So the terms are sorted by some bytes at a time. Only those that are still equal go
//! on to the next bytes.
use super::{
    bag::Bag,
    evaluation::Evaluation,
    rows::{RowCursor, RowSession, Rows},
    slot::{Slot, Slots},
};
use crate::{engine::id::Id, expressions::TermOrder};
use std::io;

/// How many bytes are compared in one pass: those of six numbers.
const BYTES: usize = 6 * size_of::<u64>();

/// The numbers that others stand for, looked up in ascending order.
pub(super) struct Names {
    rows: RowCursor,
    last: (u64, u64),
}
impl Names {
    pub fn new(rows: &Rows) -> Self {
        Self {
            rows: rows.cursor(),
            last: (0, 0),
        }
    }
    /// 0 stands for itself.
    pub async fn of(&mut self, value: u64) -> io::Result<u64> {
        if self.last.0 != value {
            let found = self.rows.seek(&[value]).await?;
            let row = found.and_then(|block| block.rows().next().map(|row| [row[0], row[1]]));
            let row = row.filter(|[known, _]| *known == value);
            let [_, name] = row.expect("each term has a place");
            self.last = (value, name);
        }
        Ok(self.last.1)
    }
}

/// A term that can still be equal to the next one.
struct Open {
    /// The place that its group has, and the bytes of this pass.
    key: [u64; 7],
    id: u64,
    place: u64,
    is_shared: bool,
}
impl Evaluation {
    /// Each different term with its place, from 1 on.
    pub async fn ranks(&mut self, terms: Rows) -> io::Result<Rows> {
        let mut ranked = RowSession::new(&self.env, 2);
        // Terms with the place of the first one that they are equal to so far.
        let mut waiting = RowSession::new(&self.env, 2);
        let mut rows = terms.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows().filter(|row| row[0] != 0) {
                waiting.push([0, row[0]]);
            }
            waiting.settle().await?;
        }
        let mut equal = waiting.finish().await?;
        let mut passed = 0;
        while !equal.is_empty() {
            let sorted = self.sorted_by_bytes(&equal, passed).await?;
            equal = self.told_apart(&sorted, &mut ranked).await?;
            passed += BYTES;
        }
        ranked.finish().await
    }
    async fn sorted_by_bytes(&mut self, equal: &Rows, passed: usize) -> io::Result<Rows> {
        let mut session = RowSession::new(&self.env, 8);
        let size = self.env.budget.texts().max(1);
        let mut rows = equal.cursor();
        while let Some(block) = rows.next().await? {
            for part in block.parts(size) {
                let ids = part.rows().map(|row| Id::from_number(row[1])).collect();
                let terms = self.calculator.terms(ids).await?;
                for row in part.rows() {
                    let order = TermOrder::of(&terms[&Id::from_number(row[1])]);
                    let rest = order.bytes().get(passed..).unwrap_or_default();
                    let mut sorted = [0; 8];
                    sorted[0] = row[0];
                    for (place, bytes) in rest.chunks(8).take(6).enumerate() {
                        let mut number = [0; 8];
                        number[..bytes.len()].copy_from_slice(bytes);
                        sorted[place + 1] = u64::from_be_bytes(number);
                    }
                    sorted[7] = row[1];
                    session.push(sorted);
                }
                session.settle().await?;
            }
        }
        session.finish().await
    }
    /// Give a place to the terms that differ from all others, and return the rest.
    async fn told_apart(&self, sorted: &Rows, ranked: &mut RowSession) -> io::Result<Rows> {
        let mut equal = RowSession::new(&self.env, 2);
        let mut last: Option<Open> = None;
        let mut before = 0;
        let mut rows = sorted.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                let mut key = [0; 7];
                key.copy_from_slice(&row[..7]);
                if last.as_ref().is_none_or(|last| last.key[0] != key[0]) {
                    before = 0;
                }
                // Bytes never end in so many zeros, so nothing follows.
                let is_over = key[1..] == [0; 6];
                let is_same = |last: &&mut Open| last.key == key && !is_over;
                let place = if let Some(last) = last.as_mut().filter(is_same) {
                    last.is_shared = true;
                    last.place
                } else {
                    key[0] + before
                };
                let next = Open {
                    key,
                    id: row[7],
                    place,
                    is_shared: last
                        .as_ref()
                        .is_some_and(|last| last.key == key && !is_over),
                };
                if let Some(done) = last.replace(next) {
                    done.leave(&mut equal, ranked);
                }
                before += 1;
            }
            equal.settle().await?;
            ranked.settle().await?;
        }
        if let Some(done) = last {
            done.leave(&mut equal, ranked);
        }
        equal.finish().await
    }
    /// Solutions with one more column, [`Slot::Row`], for the place that a value has.
    pub async fn beside_places(&mut self, bag: Bag, slot: Slot) -> io::Result<Bag> {
        let names = self.places(&bag, &Slots::from([slot])).await?;
        let bag = bag.sorted(&self.env, &[slot]).await?;
        let mut columns = bag.columns.clone();
        columns.push(Slot::Row);
        let mut session = RowSession::new(&self.env, columns.len());
        let mut names = Names::new(&names);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                let place = names.of(row[0]).await?;
                let row = row[..columns.len() - 1].iter().copied();
                session.push(row.chain([place]));
            }
            session.settle().await?;
        }
        let mut found = Bag::finish(session, columns).await?;
        found.certain = bag.certain;
        Ok(found)
    }
    /// The same relation the other way round.
    pub async fn reversed(&self, names: &Rows) -> io::Result<Rows> {
        let mut session = RowSession::new(&self.env, 2);
        let mut rows = names.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                session.push([row[1], row[0]]);
            }
            session.settle().await?;
        }
        session.finish().await
    }
}
impl Open {
    fn leave(self, equal: &mut RowSession, ranked: &mut RowSession) {
        if self.is_shared {
            equal.push([self.place, self.id]);
        } else {
            ranked.push([self.id, self.place + 1]);
        }
    }
}
