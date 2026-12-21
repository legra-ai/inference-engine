//! One task that applies rules.
use super::{
    super::{
        key::{Key, KeyRange, Order},
        run::{Copied, KeyCursor, KeySession, Keys, Run},
    },
    join::{Join, Part},
    round::{Round, Work},
    table::Table,
};
use crate::{
    cli::id::Id,
    reasoning::{Evidence, Inference, Premises},
};
use std::{collections::VecDeque, io, sync::Arc};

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
    cursors: Cursors,
    matches: u64,
}
/// What became of the conclusion of a match.
#[derive(PartialEq)]
enum Derived {
    Done,
    /// It needs [`Worker::deliver`], which can suspend.
    Waiting,
}
/// Rows seen lately; rules derive the same row many times in a row.
struct Seen {
    // bounded: at most `Seen::MOST` slots.
    slots: Box<[Key]>,
}
impl Seen {
    const MOST: u64 = 1 << 15;
    fn new(rows: u64) -> Self {
        let slots = (4 * rows).next_power_of_two().clamp(256, Self::MOST);
        Self {
            slots: vec![Key::MAX; slots as usize].into(),
        }
    }
    fn is_new(&mut self, key: Key) -> bool {
        let slot = &mut self.slots[key.slot(self.slots.len())];
        std::mem::replace(slot, key) != key
    }
}
/// Cursors that keep the rows they read last, and copies of runs in other orders.
#[derive(Default)]
struct Cursors {
    // bounded: `Cursors::MOST` cursors.
    open: VecDeque<(Keys, KeyCursor)>,
    /// The list of copies of a run has a lock, which every probe would take.
    // bounded: a few times `Cursors::MOST` copies.
    copies: VecDeque<(Arc<Run>, Copied, Keys)>,
}
impl Cursors {
    const MOST: usize = 16;
    async fn ordered(&mut self, round: &Round, run: &Arc<Run>, copied: Copied) -> io::Result<Keys> {
        if copied.order == Order::Pos {
            return Ok(run.keys.clone());
        }
        let known = self
            .copies
            .iter()
            .find(|(source, wanted, _)| Arc::ptr_eq(source, run) && *wanted == copied);
        if let Some((_, _, keys)) = known {
            return Ok(keys.clone());
        }
        let keys = run.ordered(&round.env, copied).await?;
        if self.copies.len() == 4 * Self::MOST {
            self.copies.pop_front();
        }
        self.copies.push_back((run.clone(), copied, keys.clone()));
        Ok(keys)
    }
    fn take(&mut self, keys: &Keys) -> KeyCursor {
        let known = self.open.iter().position(|(other, _)| other.is_same(keys));
        let known = known.and_then(|index| self.open.remove(index));
        known.map_or_else(|| keys.cursor(), |(_, cursor)| cursor)
    }
    fn give(&mut self, keys: Keys, cursor: KeyCursor) {
        if self.open.len() == Self::MOST {
            self.open.pop_front();
        }
        self.open.push_back((keys, cursor));
    }
}

/// The rows that a partial match looks for, and its place in the group.
type Wanted = (KeyRange, u32);

/// How the next premise is looked up for some partial matches.
struct Lookup {
    order: Order,
    /// Sorted.
    // bounded: GROUP_ROWS partial matches.
    wanted: Vec<Wanted>,
}
impl Lookup {
    fn new(join: &Join, depth: usize, group: &Table) -> Option<Self> {
        let step = &join.steps[depth];
        let pattern = step.pattern(group.rows().next()?);
        let order = match Order::covering(&pattern) {
            // Every order covers three bound terms.
            Order::Pso if pattern[2].is_some() => Order::Pos,
            order => order,
        };
        let ranges = group.rows().zip(0..);
        let mut wanted: Vec<_> = ranges
            .map(|(bindings, place)| (order.range(&step.pattern(bindings)), place))
            .collect();
        wanted.sort_unstable_by_key(|(range, place)| (range.first, *place));
        Some(Self { order, wanted })
    }
    /// Partial matches that one copy of a run serves. A copy by subject has the rows of one
    /// predicate.
    fn copies(&self) -> impl Iterator<Item = (Copied, &[Wanted])> {
        let predicate =
            |range: &KeyRange| (self.order == Order::Pso).then(|| range.first.fields()[0]);
        let parts = self
            .wanted
            .chunk_by(move |(a, _), (b, _)| predicate(a) == predicate(b));
        parts.map(move |part| {
            let copied = Copied {
                order: self.order,
                predicate: predicate(&part[0].0),
            };
            (copied, part)
        })
    }
}

impl Worker {
    pub fn new(round: Arc<Round>) -> Self {
        Self {
            derived: round.session.fork(),
            buffer: Vec::new(),
            seen: Seen::new(round.driving),
            cursors: Cursors::default(),
            matches: 0,
            round,
        }
    }
    pub async fn run(mut self) -> io::Result<KeySession> {
        let round = self.round.clone();
        while let Some(work) = round.take().await {
            let result = self.perform(&round, work).await;
            round.done();
            result?;
        }
        self.derived.extend(&self.buffer).await?;
        self.derived.flush().await?;
        round.count(self.matches);
        Ok(self.derived)
    }
    async fn perform(&mut self, round: &Round, work: Work) -> io::Result<()> {
        match work {
            Work::Drive(part) => self.drive(round, part).await,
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
        let mut rows = part.keys.range(part.range);
        // bounded: GROUP_ROWS partial matches.
        let mut group = Table::new(rule.variables);
        while let Some(keys) = rows.next().await? {
            self.matches += keys.len() as u64;
            for key in keys {
                let row = key.triple(Order::Pos);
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
        self.descend(round, (part.join, 1), &mut group).await
    }
    /// Find the rows of the premise at `depth` for some partial matches, and empty them.
    async fn descend(
        &mut self,
        round: &Round,
        (number, depth): (usize, usize),
        group: &mut Table,
    ) -> io::Result<()> {
        let join = &round.joins[number];
        if group.len() == 0 {
            return Ok(());
        }
        let Some(lookup) = Lookup::new(join, depth, group) else {
            return Ok(());
        };
        let mut next = Table::new(join.rule.variables);
        for run in join.sources[depth].iter() {
            for (copied, wanted) in lookup.copies() {
                // Most runs have no row of a rare predicate, and then need no copy.
                let of_predicate = copied.predicate.map(|p| KeyRange::prefix(&[p]));
                if of_predicate.is_some_and(|range| run.keys.estimate(range) == 0) {
                    continue;
                }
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
        group.clear();
        Box::pin(self.descend(round, (number, depth + 1), &mut next)).await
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
        for equal in wanted.chunk_by(|(a, _), (b, _)| a == b) {
            let range = equal[0].0;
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
        while let Some(keys) = rows.next().await? {
            self.matches += (keys.len() * group.len()) as u64;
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
                    if next.len() == GROUP_ROWS {
                        Box::pin(self.descend(round, (number, depth + 1), next)).await?;
                    }
                }
            }
        }
        Ok(())
    }
    /// Keep the conclusion of a match, unless it is known or something has to happen
    /// first.
    fn concludes(&mut self, round: &Round, join: &Join, row: &[Id; 3], earlier: &[Id]) -> Derived {
        if self.buffer.len() == GROUP_ROWS {
            return Derived::Waiting;
        }
        let triple = join.conclusion.row(row, earlier);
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
    async fn deliver(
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
        let triple = join.conclusion.row(row, earlier);
        if !round.needs_review(&triple) {
            self.concludes(round, join, row, earlier);
            return Ok(());
        }
        if join.restates(&triple, row, earlier) {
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
