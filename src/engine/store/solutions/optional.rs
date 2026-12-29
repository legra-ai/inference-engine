use super::{
    bag::Bag,
    evaluation::Evaluation,
    frame::Frame,
    join::Join,
    plan::Calculation,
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
        let mut read = Slots::new();
        for filter in filters {
            read.append(&mut filter.mentioned());
        }
        // A filter can hold for some starts only, and the rest is then left for the others.
        let is_same = !read.iter().any(|slot| frame.varies(*slot));
        let before = match is_same {
            true => before,
            false => frame.per_start(&self.env, before).await?,
        };
        let before = before.numbered(&self.env).await?;
        read.extend(wanted);
        let joined = self.join(frame, &before, &found, &read).inner().await?;
        let filters: Vec<_> = filters.iter().collect();
        let matched = self.keep(frame, joined, &filters, wanted).await?;
        let rest = self.others(frame, &before, &matched, wanted).await?;

        Bag::stacked(&self.env, &[matched, rest]).await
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
