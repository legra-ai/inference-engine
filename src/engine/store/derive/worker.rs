//! One task that applies rules.
use super::{
    super::{
        key::{Key, Order},
        run::{KeyCursor, KeySession, Keys},
    },
    calculate::Calculator,
    gathered::{Sorting, Writing},
    join::{Join, Part, Role},
    lookup::{Cursors, Lookup, Wanted},
    round::{Round, Work},
    table::Table,
};
use crate::{
    engine::{id::Id, work::Pace},
    reasoning::{Evidence, Inference, Premises},
};
use std::{io, sync::Arc};

/// Partial matches that are looked up together.
const GROUP_ROWS: usize = 1024;
/// Rows of one probe that are worth dividing.
const LARGE_PROBE: u64 = 128 * 1024;

pub(super) struct Worker {
    round: Arc<Round>,
    derived: KeySession,
    /// Derived rows on their way to the session.
    // bounded: GROUP_ROWS rows.
    buffer: Vec<Key>,
    seen: Seen,
    pub(super) cursors: Cursors,
    pub(super) pace: Pace,
    pub(super) calculator: Option<Calculator>,
    /// What this adds beside facts, if a rule of the round has any.
    pub(super) writing: Option<Writing>,
}
/// What became of the conclusion of a match.
#[derive(PartialEq)]
pub(super) enum Derived {
    Done,
    /// It needs [`Worker::deliver`], which can suspend.
    Waiting,
}
/// Rows seen lately; rules derive the same row many times in a row.
pub(super) struct Seen {
    // bounded: at most `Seen::MOST` slots.
    slots: Box<[Key]>,
}
impl Seen {
    const MOST: u64 = 1 << 15;
    pub fn new(rows: u64) -> Self {
        let slots = (4 * rows).next_power_of_two().clamp(256, Self::MOST);
        Self {
            slots: vec![Key::MAX; slots as usize].into(),
        }
    }
    pub fn is_new(&mut self, key: Key) -> bool {
        let slot = &mut self.slots[key.slot(self.slots.len())];
        std::mem::replace(slot, key) != key
    }
}
impl Worker {
    pub fn new(round: Arc<Round>) -> Self {
        Self {
            derived: round.session.fork(),
            buffer: Vec::new(),
            seen: Seen::new(round.driving),
            cursors: Cursors::default(),
            pace: Pace::new(round.steps.clone()),
            calculator: round.calculating.as_ref().map(Calculator::new),
            writing: round
                .aside
                .as_ref()
                .map(|aside| Writing::new(aside.fork(), round.driving)),
            round,
        }
    }
    pub async fn run(mut self) -> io::Result<(KeySession, Option<Sorting>)> {
        let round = self.round.clone();
        while let Some(work) = round.take().await {
            let result = self.perform(&round, work).await;
            round.done();
            result?;
        }
        self.derived.extend(&self.buffer).await?;
        self.derived.flush().await?;
        round.count(self.pace.end()?);
        let aside = match self.writing {
            Some(writing) => Some(writing.flush().await?),
            None => None,
        };
        Ok((self.derived, aside))
    }
    async fn perform(&mut self, round: &Round, work: Work) -> io::Result<()> {
        match work {
            Work::Drive(part) => self.drive(round, part).await,
            Work::Conclude(number) => {
                let variables = round.joins[number].rule.variables;
                let mut group = Table::new(variables);
                group.push(&vec![Id::MIN; variables]);
                self.look_up(round, (number, 0), &mut group).await
            }
            Work::Probe {
                join,
                depth,
                group,
                keys,
                order,
                range,
            } => {
                let mut rows = keys.range(range);
                let mut next = Table::new(round.joins[join].rule.variables);
                let place = (join, depth);
                self.matching(round, place, &group, &mut rows, order, &mut next)
                    .await?;
                self.descend(round, (join, depth + 1), &mut next).await
            }
        }
    }
    async fn drive(&mut self, round: &Round, part: Part) -> io::Result<()> {
        let join = &round.joins[part.join];
        let Join { rule, steps, .. } = join;
        let constants = rule.premises[steps[0].premise].constants();
        let unbound = vec![Id::MIN; rule.variables];
        let mut rows = self.cursors.take(&part.keys);
        rows.restart(part.range);
        // bounded: GROUP_ROWS partial matches.
        let mut group = Table::new(rule.variables);
        while let Some(keys) = rows.next().await? {
            self.pace.rows(keys.len() as u64).await?;
            for key in keys {
                let row = key.triple(part.order);
                let differs = |(bound, term): (&Option<Id>, &Id)| bound.is_some_and(|b| b != *term);
                if constants.iter().zip(&row).any(differs)
                    || !steps[0].admits(&row)
                    || round.hides(&row)
                {
                    continue;
                }
                if join.is_last(0) {
                    if self.concludes(round, join, &row, &unbound) == Derived::Waiting {
                        self.deliver(round, join, &row, &unbound).await?;
                    }
                    continue;
                }
                steps[0].bind(&row, &unbound, &mut group);
                if group.len() == GROUP_ROWS {
                    self.descend(round, (part.join, 1), &mut group).await?;
                }
            }
        }
        self.descend(round, (part.join, 1), &mut group).await?;
        self.cursors.give(part.keys, rows);
        Ok(())
    }
    /// Go on with some partial matches, and empty them.
    async fn descend(
        &mut self,
        round: &Round,
        (number, depth): (usize, usize),
        group: &mut Table,
    ) -> io::Result<()> {
        if depth == 1 && matches!(round.joins[number].role, Role::Choosing(_)) {
            let mut others = Self::choose(&round.joins[number], group);
            self.look_up(round, (number + 1, depth), &mut others)
                .await?;
        }
        self.look_up(round, (number, depth), group).await
    }
    /// Take out the partial matches for which the next join has fewer rows to read: those
    /// of a thing with more facts in the group than the schema has pairs for one of them.
    fn choose(join: &Join, group: &mut Table) -> Table {
        let all = std::mem::replace(group, Table::new(join.rule.variables));
        let mut others = Table::new(join.rule.variables);
        let lookup = Lookup::new(join, 1, &all);
        for facts in lookup.wanted.chunk_by(|(a, _), (b, _)| a == b) {
            for (_, place) in facts {
                let row = all.row(*place as usize);
                let is_fewer = join.steps[0]
                    .within
                    .as_ref()
                    .is_some_and(|within| within.pairs_of(row) < facts.len());
                let place = if is_fewer { &mut others } else { &mut *group };
                place.push(row);
            }
        }
        others
    }
    /// Find the rows of the premises from `depth` on for some partial matches, and empty
    /// them.
    async fn look_up(
        &mut self,
        round: &Round,
        (number, mut depth): (usize, usize),
        group: &mut Table,
    ) -> io::Result<()> {
        while group.len() > 0 {
            let filters = round.joins[number].calculations.after(depth);
            let mut later = Table::new(round.joins[number].rule.variables);
            self.calculate(filters, group, Some(&mut later)).await?;
            if later.len() > 0 {
                // They go on with a join that has read the same premises.
                let number = number + round.joins[number].waits(depth);
                Box::pin(self.look_up(round, (number, depth), &mut later)).await?;
            }
            if depth == round.joins[number].steps.len() {
                return self.complete(round, number, group).await;
            }
            *group = self.look_up_at(round, (number, depth), group).await?;
            depth += 1;
        }
        Ok(())
    }
    /// Find the rows of one premise. Gives the matches that are left for the next one.
    async fn look_up_at(
        &mut self,
        round: &Round,
        (number, depth): (usize, usize),
        group: &Table,
    ) -> io::Result<Table> {
        let join = &round.joins[number];
        let lookup = Lookup::new(join, depth, group);
        let mut next = Table::new(join.rule.variables);
        for run in join.sources[depth].iter() {
            for (copied, wanted) in lookup.copies_of(run) {
                let keys = self.cursors.ordered(round, run, copied).await?;
                let mut rows = self.cursors.take(&keys);
                let place = (number, depth);
                let probed = self
                    .probe(
                        round,
                        place,
                        (group, wanted),
                        (&keys, &mut rows),
                        lookup.order,
                        &mut next,
                    )
                    .await;
                self.cursors.give(keys, rows);
                probed?;
            }
        }
        Ok(next)
    }
    /// Look up partial matches in one run, in the order of the rows that they want.
    async fn probe(
        &mut self,
        round: &Round,
        (join, depth): (usize, usize),
        (matches, wanted): (&Table, &[Wanted]),
        (keys, rows): (&Keys, &mut KeyCursor),
        order: Order,
        next: &mut Table,
    ) -> io::Result<()> {
        // The first row after the last range without rows. Ranges before it have none
        // either, and are often most of all. Each would unpack the same rows again.
        let mut ahead = Key::MIN;
        for equal in wanted.chunk_by(|(a, _), (b, _)| a == b) {
            let range = equal[0].0;
            if range.last < ahead {
                continue;
            }
            rows.restart(range);
            if rows.fill().await?.is_none() {
                rows.restart(range.first..);
                ahead = rows.fill().await?.map_or(Key::MAX, |rows| rows[0]);
                continue;
            }
            let mut group = Table::new(round.joins[join].rule.variables);
            for (_, place) in equal {
                group.push(matches.row(*place as usize));
            }
            if keys.rows() > LARGE_PROBE && keys.estimate(range) > LARGE_PROBE {
                let group = Arc::new(group.clone());
                let parts = keys.split(range, LARGE_PROBE).into_iter();
                let parts = parts.map(|range| Work::Probe {
                    join,
                    depth,
                    group: group.clone(),
                    keys: keys.clone(),
                    order,
                    range,
                });
                if round.share(parts) {
                    continue;
                }
            }
            rows.restart(range);
            self.matching(round, (join, depth), &group, rows, order, next)
                .await?;
        }
        Ok(())
    }
    /// Combine rows with the partial matches that look for them.
    async fn matching(
        &mut self,
        round: &Round,
        (number, depth): (usize, usize),
        group: &Table,
        rows: &mut KeyCursor,
        order: Order,
        next: &mut Table,
    ) -> io::Result<()> {
        let join = &round.joins[number];
        let step = &join.steps[depth];
        // A block can have many matches, so there are pauses in it too.
        let together = (Pace::ROWS as usize / group.len().max(1)).max(1);
        while let Some(keys) = rows.next().await? {
            for keys in keys.chunks(together) {
                self.pace.rows((keys.len() * group.len()) as u64).await?;
                for key in keys {
                    let row = key.triple(order);
                    if !step.admits(&row) || round.hides(&row) {
                        continue;
                    }
                    if join.is_last(depth) {
                        for bindings in group.rows() {
                            if self.concludes(round, join, &row, bindings) == Derived::Waiting {
                                self.deliver(round, join, &row, bindings).await?;
                            }
                        }
                        continue;
                    }
                    for bindings in group.rows() {
                        step.bind(&row, bindings, next);
                        // A premise that only tests matches never has more than it got.
                        if next.len() > GROUP_ROWS {
                            Box::pin(self.descend(round, (number, depth + 1), next)).await?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    /// Keep the conclusion of a match, unless it is known or something has to happen
    /// first.
    #[inline]
    pub(super) fn concludes(
        &mut self,
        round: &Round,
        join: &Join,
        row: &[Id; 3],
        earlier: &[Id],
    ) -> Derived {
        if self.buffer.len() == GROUP_ROWS {
            return Derived::Waiting;
        }
        let triple = join.conclude(row, earlier);
        if !join.allows(&triple) {
            return Derived::Done;
        }
        if round.needs_review(&triple) {
            return Derived::Waiting;
        }
        let key = Key::new(Order::Pos, triple);
        if self.seen.is_new(key) && !join.restates(&triple, row, earlier) {
            self.buffer.push(key);
        }
        Derived::Done
    }
    /// Make room for the conclusion of a match, or hand it to the caller to review.
    pub(super) async fn deliver(
        &mut self,
        round: &Round,
        join: &Join,
        row: &[Id; 3],
        earlier: &[Id],
    ) -> io::Result<()> {
        if self.buffer.len() == GROUP_ROWS {
            self.derived.extend(&self.buffer).await?;
            self.buffer.clear();
        }
        let triple = join.conclude(row, earlier);
        if !round.needs_review(&triple) {
            self.concludes(round, join, row, earlier);
            return Ok(());
        }
        if !join.allows(&triple) || join.restates(&triple, row, earlier) {
            return Ok(());
        }
        let evidence = Evidence::Rule {
            rule: join.rule.id,
            premises: Premises::new(join.premises(row, earlier)),
        };
        let sent = round.reviewed.send(Inference { triple, evidence }).await;
        sent.map_err(|_| io::Error::other("the round was abandoned"))
    }
}
