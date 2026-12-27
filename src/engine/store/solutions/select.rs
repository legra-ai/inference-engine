//! What a `SELECT` does with the solutions of its pattern.
use super::{
    super::Env,
    bag::Bag,
    evaluation::Evaluation,
    frame::Frame,
    plan::{Select, Slice},
    rows::RowSession,
    slot::{Slot, Slots},
};
use std::{io, sync::Arc};

impl Evaluation {
    /// The solutions of a `SELECT`, with those columns of `wanted` that it projects. The other
    /// variables of its pattern have nothing to do with those of the same names around it.
    pub async fn select(
        &mut self,
        frame: &Arc<Frame>,
        select: &Select,
        wanted: &Slots,
    ) -> io::Result<Bag> {
        let projected = select.projected();
        // Solutions can differ in a variable that nobody reads later.
        let own = match select.is_distinct {
            true => projected.clone(),
            false => &projected & wanted,
        };
        let mut read = own.clone();
        for (value, _) in &select.calculated {
            read.append(&mut value.mentioned());
        }
        let mut found = self.whole(frame, select, read.clone()).await?;
        for (value, slot) in &select.calculated {
            let bound = self.bind(frame, found, value, *slot, &read);
            found = Box::pin(bound).await?;
        }
        let is_left = |slot: &Slot| *slot == Slot::Start || projected.contains(slot);
        found.certain.retain(is_left);
        let is_own = |slot: Slot| slot == Slot::Start || own.contains(&slot);
        let columns = Bag::arranged(found.columns.iter().copied(), is_own, &[]);
        let found = match select.is_distinct {
            true => found.distinct(&self.env, columns).await?,
            false => found.with_columns(&self.env, columns).await?,
        };
        match select.slice {
            Some(slice) => {
                let found = frame.per_start(&self.env, found).await?;
                found.sliced(&self.env, slice).await
            }
            None => Ok(found),
        }
    }
    /// The solutions of the pattern of a query, joined with the `VALUES` after it.
    async fn whole(&self, frame: &Arc<Frame>, select: &Select, wanted: Slots) -> io::Result<Bag> {
        let Some(table) = &select.table else {
            return self.group(frame, &select.group, wanted).await;
        };
        let compared = &wanted | &table.columns.iter().copied().collect();
        let found = self.group(frame, &select.group, compared).await?;
        let table = self.table(frame, table).await?;
        self.join(frame, &found, &table, &wanted).inner().await
    }
}
impl Bag {
    /// A part of the solutions of each start, in the order that they have. The first column has
    /// the starts.
    async fn sliced(&self, env: &Arc<Env>, slice: Slice) -> io::Result<Self> {
        let sources = self.sources(&self.columns);
        let mut session = RowSession::new(env, self.columns.len());
        // The start of the last row, and how many it had before.
        let (mut start, mut before) = (None, 0);
        let mut rows = self.rows.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                if start.replace(row[0]) != Some(row[0]) {
                    before = 0;
                }
                if before >= slice.offset && before - slice.offset < slice.limit {
                    session.push(sources.iter().map(|source| source.alone(row)));
                }
                before += 1;
            }
            session.settle().await?;
        }
        let mut left = Self::finish(session, self.columns.clone()).await?;
        left.certain.clone_from(&self.certain);
        Ok(left)
    }
}
