use super::{
    super::Env,
    bag::{Bag, Source},
    join::Join,
    rows::RowSession,
    slot::{Slot, Slots},
};
use std::{collections::BTreeMap, io, sync::Arc};

/// Where a variable gets its value from outside.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Given {
    /// Every basic graph pattern is joined with it, as SHACL says.
    Patterns,
    /// Every group starts with it, as SPARQL says of the solution that an `EXISTS` is about.
    Groups,
}

/// What an evaluation starts with: that of the whole query, or that of an `EXISTS`, which is
/// evaluated once for each different solution that asks.
pub(super) struct Frame {
    /// The starts, with their values.
    pub starts: Bag,
    /// The variables with a value from outside.
    // bounded: by the text of one query, as below.
    pub given: Slots,
    /// Those that a group starts with.
    pub from_group: Slots,
    /// The values that do not depend on the start.
    pub fixed: BTreeMap<Slot, u64>,
}
impl Frame {
    pub fn new(starts: Bag) -> Self {
        Self {
            starts,
            given: Slots::new(),
            from_group: Slots::new(),
            fixed: BTreeMap::new(),
        }
    }
    /// Say that a variable has a value from outside: always the same one, or one of the starts.
    pub fn give(&mut self, slot: Slot, given: Given, fixed: Option<u64>) {
        self.given.insert(slot);
        if given == Given::Groups {
            self.from_group.insert(slot);
        }
        if let Some(value) = fixed {
            self.fixed.insert(slot, value);
        }
    }
    pub fn varies(&self, slot: Slot) -> bool {
        self.given.contains(&slot) && !self.fixed.contains_key(&slot)
    }
    /// Give a relation columns for these variables, as far as it has them for certain.
    pub async fn provide(
        &self,
        env: &Arc<Env>,
        bag: Bag,
        wanted: impl IntoIterator<Item = &Slot>,
    ) -> io::Result<Bag> {
        let missing = wanted.into_iter().copied();
        let missing = missing.filter(|slot| {
            self.given.contains(slot) && bag.certain.contains(slot) && !bag.has(*slot)
        });
        let missing: Slots = missing.collect();
        if missing.is_empty() {
            return Ok(bag);
        }
        let mut provided = bag;
        if missing.iter().any(|slot| self.varies(*slot)) {
            provided = self.join_starts(env, &provided, &missing, &[]).await?;
        }
        if missing.iter().any(|slot| self.fixed.contains_key(slot)) {
            let columns = provided.columns.clone();
            let mut sources = provided.sources(&columns);
            provided.columns = columns;
            for slot in &missing {
                if let Some(value) = self.fixed.get(slot) {
                    provided.columns.push(*slot);
                    sources.push(Source::Value(*value));
                }
            }
            let mut session = RowSession::new(env, provided.columns.len());
            provided.copy_to(&mut session, &sources, |_| true).await?;
            provided.rows = session.finish().await?;
        }
        Ok(provided)
    }
    /// The solutions of each start. Those that all starts have are repeated.
    pub async fn per_start(&self, env: &Arc<Env>, bag: Bag) -> io::Result<Bag> {
        if bag.has(Slot::Start) {
            return Ok(bag);
        }
        self.join_starts(env, &bag, &Slots::new(), &[]).await
    }
    /// Join solutions with some values of the starts. Those `on` are compared.
    pub async fn join_starts(
        &self,
        env: &Arc<Env>,
        bag: &Bag,
        values: &Slots,
        on: &[Slot],
    ) -> io::Result<Bag> {
        self.join_with(env, bag, &(&bag.slots() | values), on).await
    }
    /// Give solutions the values that variables have outside, in columns of their own.
    pub async fn with_outside(
        &self,
        env: &Arc<Env>,
        bag: &Bag,
        variables: &Slots,
    ) -> io::Result<Bag> {
        let outside = variables.iter().filter_map(|slot| slot.outside());
        let wanted = outside.chain(bag.columns.iter().copied()).collect();
        self.join_with(env, bag, &wanted, &[]).await
    }
    async fn join_with(
        &self,
        env: &Arc<Env>,
        bag: &Bag,
        wanted: &Slots,
        on: &[Slot],
    ) -> io::Result<Bag> {
        let mut starts = self.starts.clone();
        for slot in &mut starts.columns {
            // One that nobody asked for must not count as a value of the solutions.
            let is_new = wanted.contains(slot) && !bag.has(*slot);
            if let Some(outside) = slot.outside()
                && !is_new
                && !on.contains(slot)
            {
                *slot = outside;
            }
        }
        starts.certain = starts.slots();
        let join = Join {
            env,
            left: bag,
            right: &starts,
            given: &self.given,
            on,
            wanted,
            first: &[Slot::Start],
        };
        join.inner().await
    }
}
