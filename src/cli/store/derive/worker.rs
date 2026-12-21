//! One task that applies rules.
use super::{
    super::{
        key::{Key, KeyRange, Order},
        run::{Copied, KeyCursor, KeySession, Keys, Run},
    },
    join::{Join, Part},
    round::{Round, Work},
    rule::Bindings,
};
use crate::{
    cli::id::Id,
    reasoning::{Evidence, Inference, Premises, plan::VARIABLES},
};
use std::{collections::VecDeque, io, sync::Arc};

/// Bindings that are looked up together.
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

/// How the next premise is looked up for some bindings.
struct Lookup {
    order: Order,
    /// The rows of each binding, sorted by them.
    // bounded: GROUP_ROWS bindings.
    wanted: Vec<(KeyRange, Bindings)>,
}
impl Lookup {
    fn new(join: &Join, depth: usize, group: &mut Vec<Bindings>) -> Option<Self> {
        let step = &join.steps[depth];
        let pattern = step.pattern(group.first()?);
        let order = match Order::covering(&pattern) {
            // Every order covers three bound terms.
            Order::Pso if pattern[2].is_some() => Order::Pos,
            order => order,
        };
        let ranges = group.drain(..);
        let mut wanted: Vec<_> = ranges
            .map(|bindings| (order.range(&step.pattern(&bindings)), bindings))
            .collect();
        wanted.sort_unstable_by_key(|(range, _)| range.first);
        Some(Self { order, wanted })
    }
    /// Bindings that one copy of a run serves. A copy by subject has the rows of one
    /// predicate.
    fn copies(&self) -> impl Iterator<Item = (Copied, &[(KeyRange, Bindings)])> {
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
                let mut next = Vec::new();
                let place = (join, depth);
                self.matching(round, place, &group, &mut rows, order, &mut next)
                    .await?;
                self.descend(round, (join, depth + 1), &mut next).await
            }
        }
    }
    async fn drive(&mut self, round: &Round, part: Part) -> io::Result<()> {
        let step = &round.joins[part.join].steps[0];
        let constants = step.constants();
        let mut rows = part.keys.range(part.range);
        // bounded: GROUP_ROWS bindings.
        let mut group = Vec::new();
        while let Some(keys) = rows.next().await? {
            self.matches += keys.len() as u64;
            for key in keys {
                let row = key.triple(Order::Pos);
                let mut bindings = [Id::MIN; VARIABLES];
                let differs = |(bound, term): (&Option<Id>, &Id)| bound.is_some_and(|b| b != *term);
                if constants.iter().zip(&row).any(differs)
                    || !step.bind(&row, &mut bindings)
                    || round.hides(&row)
                {
                    continue;
                }
                group.push(bindings);
                if group.len() == GROUP_ROWS {
                    self.descend(round, (part.join, 1), &mut group).await?;
                }
            }
        }
        self.descend(round, (part.join, 1), &mut group).await
    }
    /// Find the rows of the premise at `depth` for some bindings, which it empties.
    async fn descend(
        &mut self,
        round: &Round,
        (number, depth): (usize, usize),
        group: &mut Vec<Bindings>,
    ) -> io::Result<()> {
        let join = &round.joins[number];
        if depth == join.steps.len() {
            for bindings in group.drain(..) {
                self.derive(round, join, &bindings).await?;
            }
            return Ok(());
        }
        let Some(lookup) = Lookup::new(join, depth, group) else {
            return Ok(());
        };
        let mut next = Vec::new();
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
                        wanted,
                        (&keys, &mut rows),
                        lookup.order,
                        &mut next,
                    )
                    .await;
                self.cursors.give(keys, rows);
                probed?;
            }
        }
        Box::pin(self.descend(round, (number, depth + 1), &mut next)).await
    }
    /// Look up sorted bindings in one run.
    async fn probe(
        &mut self,
        round: &Round,
        (join, depth): (usize, usize),
        wanted: &[(KeyRange, Bindings)],
        (keys, rows): (&Keys, &mut KeyCursor),
        order: Order,
        next: &mut Vec<Bindings>,
    ) -> io::Result<()> {
        for equal in wanted.chunk_by(|(a, _), (b, _)| a == b) {
            let range = equal[0].0;
            let group: Vec<_> = equal.iter().map(|(_, bindings)| *bindings).collect();
            if keys.rows() > LARGE_PROBE && keys.estimate(range) > LARGE_PROBE {
                let group: Arc<[_]> = group.as_slice().into();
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
    /// Combine rows with the bindings that look for them.
    async fn matching(
        &mut self,
        round: &Round,
        (join, depth): (usize, usize),
        group: &[Bindings],
        rows: &mut KeyCursor,
        order: Order,
        next: &mut Vec<Bindings>,
    ) -> io::Result<()> {
        let step = &round.joins[join].steps[depth];
        while let Some(keys) = rows.next().await? {
            self.matches += (keys.len() * group.len()) as u64;
            for key in keys {
                let row = key.triple(order);
                if round.hides(&row) {
                    continue;
                }
                for bindings in group {
                    let mut bindings = *bindings;
                    if step.bind(&row, &mut bindings) {
                        next.push(bindings);
                    }
                    if next.len() == GROUP_ROWS {
                        Box::pin(self.descend(round, (join, depth + 1), next)).await?;
                    }
                }
            }
        }
        Ok(())
    }
    async fn derive(&mut self, round: &Round, join: &Join, bindings: &Bindings) -> io::Result<()> {
        let rule = &join.rule;
        let triple = rule.head.row(bindings);
        // Reflexive schema facts make many rules restate one of their premises.
        let is_premise = || rule.body.iter().any(|atom| atom.row(bindings) == triple);
        if round.needs_review(&triple) {
            if is_premise() {
                return Ok(());
            }
            let premises: Vec<_> = rule.body.iter().map(|atom| atom.row(bindings)).collect();
            let premises = match premises.as_slice() {
                [first] => Some(Premises::One(*first)),
                [first, second] => Some(Premises::Two([*first, *second])),
                _ => None,
            };
            let (Some(rule), Some(premises)) = (rule.id, premises) else {
                return Err(io::Error::other("a proof of this form is not supported"));
            };
            let evidence = Evidence::Rule { rule, premises };
            let sent = round.reviewed.send(Inference { triple, evidence }).await;
            return sent.map_err(|_| io::Error::other("the round was abandoned"));
        }
        let key = Key::new(Order::Pos, triple);
        if !self.seen.is_new(key) || is_premise() {
            return Ok(());
        }
        self.buffer.push(key);
        if self.buffer.len() == GROUP_ROWS {
            self.derived.extend(&self.buffer).await?;
            self.buffer.clear();
        }
        Ok(())
    }
}
