use super::{
    bag::Bag,
    evaluation::Evaluation,
    frame::Frame,
    join::Join,
    plan::Calculation,
    rows::RowSession,
    slot::{Slot, Slots},
};
use std::io;

impl Evaluation {
    /// The solutions so far, with those of an `OPTIONAL` that fit and make its filters true.
    pub async fn optional(
        &mut self,
        frame: &Frame,
        before: Bag,
        found: Bag,
        filters: &[Calculation],
        wanted: &Slots,
    ) -> io::Result<Bag> {
        let join = self.join(frame, &before, &found, wanted);
        if filters.is_empty() && join.is_certain() {
            return join.or_left().await;
        }
        let before = before.numbered(&self.env).await?;
        let mut read = wanted.clone();
        for filter in filters {
            read.append(&mut filter.mentioned());
        }
        let joined = self.join(frame, &before, &found, &read).inner().await?;
        let matched = self.keep(frame, joined, filters, wanted).await?;
        let rest = self.others(frame, &before, &matched, wanted).await?;

        let is_wanted = |slot| slot != Slot::Row;
        let columns = matched.columns.iter().chain(&rest.columns).copied();
        let columns = Bag::arranged(columns, is_wanted, &[]);
        let mut session = RowSession::new(&self.env, columns.len());
        for part in [&matched, &rest] {
            let sources = part.sources(&columns);
            part.copy_to(&mut session, &sources, |_| true).await?;
        }
        let mut all = Bag::finish(session, columns).await?;
        all.certain = before.certain;
        Ok(all)
    }
    /// The solutions that no other one fits with which they share a variable.
    pub async fn minus(
        &self,
        frame: &Frame,
        before: &Bag,
        found: &Bag,
        wanted: &Slots,
    ) -> io::Result<Bag> {
        let shared = &before.slots() & &found.slots();
        if !shared.iter().any(|slot| matches!(slot, Slot::Variable(_))) {
            return Ok(before.clone());
        }
        let join = self.join(frame, before, found, wanted);
        if join.is_certain() {
            return join.unmatched().await;
        }
        let before = before.numbered(&self.env).await?;
        let none = Slots::new();
        let join = self.join(frame, &before, found, &none);
        let matched = join.matched(true).await?;
        self.others(frame, &before, &matched, wanted).await
    }
    /// The numbered solutions that are not among others.
    async fn others(
        &self,
        frame: &Frame,
        before: &Bag,
        matched: &Bag,
        wanted: &Slots,
    ) -> io::Result<Bag> {
        let matched = matched.distinct(&self.env, vec![Slot::Row]).await?;
        let join = Join {
            on: &[Slot::Row],
            ..self.join(frame, before, &matched, wanted)
        };
        join.unmatched().await
    }
}
