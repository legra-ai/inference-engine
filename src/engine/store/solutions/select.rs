//! What a `SELECT` does with the solutions of its pattern.
use super::{
    bag::Bag,
    evaluation::Evaluation,
    frame::Frame,
    order::Ordering,
    plan::Select,
    slot::{Slot, Slots},
};
use std::{io, sync::Arc};

impl Evaluation {
    /// The solutions of a `SELECT`, with those columns of `wanted` that it projects. The other
    /// variables of its pattern have nothing to do with those of the same names around it.
    ///
    /// Only the solutions of the whole query are a sequence. If they have an order, their place
    /// is in the first column.
    pub async fn select(
        &mut self,
        frame: &Arc<Frame>,
        select: &Select,
        wanted: &Slots,
        is_sequence: bool,
    ) -> io::Result<Bag> {
        let projected = select.projected();
        // Solutions can differ in a variable that nobody reads later.
        let own = match select.is_distinct {
            true => projected.clone(),
            false => &projected & wanted,
        };
        let has_slice = select.slice.is_some();
        // It makes no difference which ones are left of solutions without variables.
        let is_ordered = is_sequence && !select.order.is_empty() || has_slice && !own.is_empty();
        let is_numbered = is_sequence && !select.order.is_empty();
        let mut read = own.clone();
        let mut calculated: Vec<_> = select.calculated.iter().collect();
        if is_ordered {
            read.extend(select.order.iter().map(|key| key.slot));
            calculated.extend(&select.ordered_by);
        }
        for (value, _) in &calculated {
            read.append(&mut value.mentioned());
        }
        let mut found = Box::pin(self.whole(frame, select, read.clone())).await?;
        for (value, slot) in calculated {
            let bound = self.bind(frame, found, value, *slot, &read);
            found = Box::pin(bound).await?;
        }
        if is_ordered {
            let is_distinct = select.is_distinct && !select.order.is_empty();
            if select.is_distinct && !is_distinct {
                let is_own = |slot: Slot| slot == Slot::Start || own.contains(&slot);
                let columns = Bag::arranged(found.columns.iter().copied(), is_own, &[]);
                found = found.distinct(&self.env, columns).await?;
            }
            let ordering = Ordering {
                keys: &select.order,
                is_distinct,
                slice: select.slice,
                own: &own,
                is_numbered,
            };
            found = Box::pin(self.ordered(frame, found, &ordering)).await?;
        } else {
            let is_own = |slot: Slot| slot == Slot::Start || own.contains(&slot);
            let columns = Bag::arranged(found.columns.iter().copied(), is_own, &[]);
            found = match select.is_distinct {
                true => found.distinct(&self.env, columns).await?,
                false => found.with_columns(&self.env, columns).await?,
            };
            if let Some(slice) = select.slice {
                // All are the same, so only their number counts.
                let ordering = Ordering {
                    keys: &[],
                    is_distinct: false,
                    slice: Some(slice),
                    own: &own,
                    is_numbered,
                };
                found = frame.per_start(&self.env, found).await?;
                found = self.sliced(&found, &[], &Slots::new(), &ordering).await?;
            }
        }
        let is_left = |slot: &Slot| *slot == Slot::Start || projected.contains(slot);
        found.certain.retain(is_left);
        Ok(found)
    }
    /// The solutions of the pattern of a query or its groups, joined with the `VALUES` after
    /// it.
    async fn whole(
        &mut self,
        frame: &Arc<Frame>,
        select: &Select,
        wanted: Slots,
    ) -> io::Result<Bag> {
        let mut compared = wanted.clone();
        compared.extend(select.table.iter().flat_map(|table| &table.columns));
        let found = match &select.grouping {
            Some(grouping) => Box::pin(self.grouped(frame, &select.group, grouping)).await?,
            None => {
                let mut read = compared.clone();
                for condition in &select.having {
                    read.append(&mut condition.mentioned());
                }
                self.group(frame, &select.group, read).await?
            }
        };
        let having: Vec<_> = select.having.iter().collect();
        let found = self.keep(frame, found, &having, &compared).await?;
        let Some(table) = &select.table else {
            return Ok(found);
        };
        let table = self.table(frame, table).await?;
        self.join(frame, &found, &table, &wanted).inner().await
    }
}
