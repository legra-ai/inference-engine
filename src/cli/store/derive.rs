//! Applies compiled rules to whole runs, on every worker.
//!
//! Work is split by blocks of the rows that drive a join. Each worker sorts what it
//! derives, drops duplicates, and subtracts the known rows when they are close
//! together. One merge then combines the workers' runs and subtracts the rest. The
//! result is a set, so it does not depend on which worker did what.
use super::{
    Env,
    key::{Key, KeyRange, Order},
    relation::View,
    run::{Run, RunBuilder, RunCursor},
    sort::{Subtraction, merge},
};
use crate::{
    cli::id::{Id, TermClass},
    reasoning::{
        Evidence, Inference, Premises,
        bulk::Review,
        plan::{Body, Clause, Slot, VARIABLES},
    },
};
use rdf_reasoning::RuleId;
use std::{
    collections::VecDeque,
    io,
    ops::Range,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
use tokio::{
    sync::{Notify, mpsc},
    task::JoinSet,
};

type Bindings = [Id; VARIABLES];

/// The most blocks of the driving rows that make one piece of work.
const DRIVING_BLOCKS: usize = 16;
/// Blocks of one probe that are worth dividing.
const LARGE_PROBE: usize = 32;
/// Driving rows that share a probe.
const GROUP_ROWS: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub(in crate::cli) enum Operand {
    Constant(Id),
    Variable(usize),
}
impl Operand {
    fn value(self, bindings: &Bindings) -> Id {
        match self {
            Self::Constant(id) => id,
            Self::Variable(index) => bindings[index],
        }
    }
}
pub(in crate::cli) type Atom = [Operand; 3];

/// Reads one premise when the ones before it are bound.
struct Step {
    /// Position in the rule.
    premise: usize,
    atom: Atom,
    bound: [bool; 3],
    /// Fields that have to equal another one of the same row.
    equal: Vec<[usize; 2]>,
}
impl Step {
    fn new(premise: usize, atom: Atom, known: &mut Vec<usize>) -> Self {
        let bound = atom.map(|operand| match operand {
            Operand::Constant(_) => true,
            Operand::Variable(index) => known.contains(&index),
        });
        let mut equal = Vec::new();
        for (field, operand) in atom.iter().enumerate() {
            let Operand::Variable(index) = operand else {
                continue;
            };
            let same = |other: &Operand| matches!(other, Operand::Variable(i) if i == index);
            if let Some(other) = atom[..field].iter().position(same) {
                equal.push([other, field]);
            }
            known.push(*index);
        }
        Self {
            premise,
            atom,
            bound,
            equal,
        }
    }
    fn pattern(&self, bindings: &Bindings) -> [Option<Id>; 3] {
        std::array::from_fn(|field| self.bound[field].then(|| self.atom[field].value(bindings)))
    }
    /// Take the values of a row that matches the pattern.
    fn bind(&self, row: &[Id; 3], bindings: &mut Bindings) -> bool {
        if self.equal.iter().any(|[a, b]| row[*a] != row[*b]) {
            return false;
        }
        for (operand, value) in self.atom.iter().zip(row) {
            if let Operand::Variable(index) = operand {
                bindings[*index] = *value;
            }
        }
        true
    }
}

/// A rule with any number of premises, as identifiers.
#[derive(Clone, Debug)]
pub(in crate::cli) struct Rule {
    /// Which shared rule this is; proofs name it.
    pub id: Option<RuleId>,
    pub head: Atom,
    /// The premises of the shared rule, and then any that only limit it.
    // bounded: the premises of one finite rule.
    pub body: Vec<Atom>,
    /// How many premises the shared rule has.
    pub premises: usize,
}
impl Rule {
    pub fn compiled(clause: &Clause<Id>) -> Self {
        let atom = |slots: &[Slot<Id>; 3]| {
            std::array::from_fn(|field| match &slots[field] {
                Slot::Constant(id) => Operand::Constant(*id),
                Slot::Variable(index) => Operand::Variable(*index),
            })
        };
        let body = match &clause.body {
            Body::One(first) => vec![atom(&first.0)],
            Body::Two([first, second]) => vec![atom(&first.0), atom(&second.0)],
        };
        Self {
            id: Some(clause.id),
            head: atom(&clause.head.0),
            premises: body.len(),
            body,
        }
    }
    /// The same rule, applied only where further statements hold.
    pub fn guarded_by(&self, guards: impl IntoIterator<Item = Atom>) -> Self {
        let mut rule = self.clone();
        rule.body.extend(guards);
        rule
    }
    /// The same rule for one value of a variable. `None` if it is a constant.
    pub fn with(&self, variable: Operand, value: Id) -> Option<Self> {
        let Operand::Variable(index) = variable else {
            return None;
        };
        let replace = |operand: Operand| match operand {
            Operand::Variable(other) if other == index => Operand::Constant(value),
            operand => operand,
        };
        Some(Self {
            head: self.head.map(replace),
            body: self.body.iter().map(|atom| atom.map(replace)).collect(),
            ..self.clone()
        })
    }
    /// The premises in the order in which they are read, from the driving one.
    /// Next comes the premise with the most bound terms; of equals, the smallest.
    fn steps(&self, driving: usize, rows: &[u64]) -> Vec<Step> {
        let mut known = Vec::new();
        let mut steps = vec![Step::new(driving, self.body[driving], &mut known)];
        let mut left: Vec<_> = (0..self.body.len()).filter(|i| *i != driving).collect();
        while !left.is_empty() {
            let rank = |premise: &usize| {
                let bound = self.body[*premise].iter().filter(|operand| match operand {
                    Operand::Constant(_) => true,
                    Operand::Variable(index) => known.contains(index),
                });
                (std::cmp::Reverse(bound.count()), rows[*premise])
            };
            let best = (0..left.len()).min_by_key(|i| rank(&left[*i]));
            let premise = left.remove(best.expect("a premise is left"));
            steps.push(Step::new(premise, self.body[premise], &mut known));
        }
        steps
    }
}

/// One rule driven by the rows of one premise.
struct Join {
    rule: Rule,
    steps: Vec<Step>,
    /// The runs that each step reads. The first are the driving ones.
    sources: Vec<Arc<[Arc<Run>]>>,
}
/// The rows of one predicate at most, or of all.
fn estimate(runs: &[Arc<Run>], range: &KeyRange) -> u64 {
    let blocks = runs.iter().map(|run| {
        let covering = run.covering(range).len() as u64;
        covering * run.rows / (run.blocks().len() as u64).max(1)
    });
    blocks.sum()
}
impl Join {
    fn all(rules: &[Rule], view: &View, earlier: Option<&View>) -> Vec<Self> {
        let current: Arc<[_]> = view.runs().into();
        let old: Arc<[_]> = earlier.map(View::runs).unwrap_or_default().into();
        let added: Arc<[_]> = earlier
            .map_or_else(|| view.runs(), |e| view.added(e))
            .into();
        let mut joins = Vec::new();
        for rule in rules {
            let rows: Vec<_> = rule
                .body
                .iter()
                .map(|atom| {
                    let constant = atom.map(|operand| match operand {
                        Operand::Constant(id) => Some(id),
                        Operand::Variable(_) => None,
                    });
                    let bound = [None, constant[1], constant[1].and(constant[2])];
                    estimate(&current, &Order::Pos.range(&bound))
                })
                .collect();
            // Without an earlier view one premise drives the whole rule: the one
            // with the fewest rows. With one, each premise in turn reads only the
            // added rows, the ones before it the earlier rows, and the ones after it
            // all, so that no combination is derived twice.
            let driving: Vec<_> = match earlier {
                Some(_) => (0..rule.body.len()).collect(),
                None => (0..rule.body.len())
                    .min_by_key(|i| rows[*i])
                    .into_iter()
                    .collect(),
            };
            for driving in driving {
                let steps = rule.steps(driving, &rows);
                let sources = steps
                    .iter()
                    .map(|step| match step.premise.cmp(&driving) {
                        std::cmp::Ordering::Equal => added.clone(),
                        std::cmp::Ordering::Less if earlier.is_some() => old.clone(),
                        _ => current.clone(),
                    })
                    .collect();
                joins.push(Self {
                    rule: rule.clone(),
                    steps,
                    sources,
                });
            }
        }
        joins
    }
}

enum Work {
    /// Blocks of the driving rows of a join.
    Drive {
        join: usize,
        run: Arc<Run>,
        range: KeyRange,
        blocks: Range<usize>,
    },
    /// Blocks of one large probe for a group of driving rows.
    Probe {
        join: usize,
        group: Arc<Vec<Bindings>>,
        run: Arc<Run>,
        order: Order,
        range: KeyRange,
        blocks: Range<usize>,
    },
}

/// What all workers of a round share.
struct Round {
    env: Arc<Env>,
    joins: Vec<Join>,
    known: Vec<Arc<Run>>,
    hidden: Arc<[[Id; 3]]>,
    review: Option<Review<Id>>,
    reviewed: mpsc::Sender<Inference<Id>>,
    matches: AtomicU64,
    // bounded: one entry per DRIVING_BLOCKS blocks of the added rows and rule, and
    // per LARGE_PROBE blocks of a probe with as many matches.
    work: Mutex<VecDeque<Work>>,
    busy: AtomicUsize,
    idle: Notify,
}
/// Sorted new rows of one worker.
struct Derived {
    runs: Vec<Arc<Run>>,
    /// Whether the known rows were subtracted from every run.
    subtracted: bool,
}

/// A round in progress. Dropping it stops the workers.
pub(in crate::cli) struct Derivation {
    round: Arc<Round>,
    reviewed: mpsc::Receiver<Inference<Id>>,
    workers: JoinSet<io::Result<Derived>>,
    runs: Vec<Arc<Run>>,
    subtracted: bool,
}
pub(in crate::cli) enum Event {
    Review(Inference<Id>),
    /// The new rows, and how many rows were examined.
    Done(Run, u64),
}
impl Derivation {
    pub fn start(
        env: &Arc<Env>,
        rules: &[Rule],
        view: &View,
        earlier: Option<&View>,
        hidden: Arc<[[Id; 3]]>,
        review: Option<Review<Id>>,
    ) -> Self {
        let joins = Join::all(rules, view, earlier);
        let mut work = VecDeque::new();
        for (join, Join { steps, sources, .. }) in joins.iter().enumerate() {
            let pattern = steps[0].pattern(&[Id::MIN; VARIABLES]);
            // Rows with a bound object but no bound predicate are filtered instead.
            let covered = [None, pattern[1], pattern[1].and(pattern[2])];
            let range = Order::Pos.range(&covered);
            // Few rows can still have many matches, so they get small pieces.
            let blocks = sources[0].iter().map(|run| run.covering(&range).len());
            let piece = blocks.sum::<usize>() / (4 * env.budget.workers());
            let piece = piece.clamp(1, DRIVING_BLOCKS);
            for run in sources[0].iter() {
                let covering = run.covering(&range);
                for start in covering.clone().step_by(piece) {
                    work.push_back(Work::Drive {
                        join,
                        run: run.clone(),
                        range,
                        blocks: start..covering.end.min(start + piece),
                    });
                }
            }
        }
        // Rows that are already known show up in every run of the view.
        let (sender, reviewed) = mpsc::channel(256);
        let round = Arc::new(Round {
            env: env.clone(),
            joins,
            known: view.runs(),
            hidden,
            review,
            reviewed: sender,
            matches: AtomicU64::new(0),
            work: Mutex::new(work),
            busy: AtomicUsize::new(0),
            idle: Notify::new(),
        });
        let mut workers = JoinSet::new();
        let queued = round.queue().len();
        for _ in 0..env.budget.workers().min(queued.max(1)) {
            workers.spawn(Worker::new(round.clone()).run());
        }
        Self {
            round,
            reviewed,
            workers,
            runs: Vec::new(),
            subtracted: true,
        }
    }
    pub async fn next(&mut self) -> io::Result<Event> {
        loop {
            tokio::select! {
                Some(inference) = self.reviewed.recv() => return Ok(Event::Review(inference)),
                worker = self.workers.join_next() => match worker {
                    Some(derived) => {
                        let derived = derived.map_err(io::Error::other)??;
                        self.runs.extend(derived.runs);
                        self.subtracted &= derived.subtracted;
                    }
                    None => match self.reviewed.try_recv() {
                        Ok(inference) => return Ok(Event::Review(inference)),
                        Err(_) => break,
                    },
                },
            }
        }
        let known: &[_] = if self.subtracted {
            &[]
        } else {
            &self.round.known
        };
        let run = merge(&self.round.env, std::mem::take(&mut self.runs), known).await?;
        Ok(Event::Done(run, self.round.matches.load(Ordering::Relaxed)))
    }
}

impl Round {
    fn queue(&self) -> std::sync::MutexGuard<'_, VecDeque<Work>> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The next piece of work. `None` when no worker can add any more.
    async fn take(&self) -> Option<Work> {
        loop {
            let changed = self.idle.notified();
            let mut changed = std::pin::pin!(changed);
            changed.as_mut().enable();
            {
                let mut queue = self.queue();
                if let Some(work) = queue.pop_front() {
                    self.busy.fetch_add(1, Ordering::SeqCst);
                    return Some(work);
                }
                if self.busy.load(Ordering::SeqCst) == 0 {
                    return None;
                }
            }
            changed.await;
        }
    }
    fn done(&self) {
        // Under the lock, so that no worker sees an empty queue in between.
        let queue = self.queue();
        let left = self.busy.fetch_sub(1, Ordering::SeqCst) - 1;
        if left == 0 && queue.is_empty() {
            self.idle.notify_waiters();
        }
    }
    fn needs_review(&self, [s, p, o]: &[Id; 3]) -> bool {
        let Some(review) = &self.review else {
            return false;
        };
        let class = |term: &Id| review.classes.iter().find(|(class, _)| class == term);
        if *p == review.subclass {
            return class(o).is_some() && class(s).is_some();
        }
        if *p != review.rdf_type {
            return false;
        }
        let Some((_, certain)) = class(o) else {
            return false;
        };
        match s.class() {
            TermClass::Literal(Some(datatype)) => {
                review.map.contains(datatype) && !certain.contains(datatype)
            }
            _ => class(s).is_some(),
        }
    }
}

struct Worker {
    round: Arc<Round>,
    /// Rows seen lately; rules derive the same row many times in a row.
    // bounded: a fixed number of slots.
    seen: Box<[Key]>,
    buffer: Vec<Key>,
    limit: usize,
    derived: Derived,
    /// Cursors that keep the block they read last.
    // bounded: CURSORS cursors.
    cursors: VecDeque<(Arc<Run>, RunCursor)>,
    /// Copies of runs in other orders that were used lately.
    // bounded: a few times CURSORS copies.
    copies: VecDeque<Copy>,
    matches: u64,
}
const CURSORS: usize = 16;
/// A run, the order and predicate of a copy, and the copy.
type Copy = (Arc<Run>, (Order, Option<u64>), Arc<Run>);

impl Worker {
    const SEEN: usize = 1 << 15;
    fn new(round: Arc<Round>) -> Self {
        Self {
            limit: round.env.budget.sorted_rows(),
            round,
            seen: vec![Key::MAX; Self::SEEN].into(),
            buffer: Vec::new(),
            derived: Derived {
                runs: Vec::new(),
                subtracted: true,
            },
            cursors: VecDeque::new(),
            copies: VecDeque::new(),
            matches: 0,
        }
    }
    async fn run(mut self) -> io::Result<Derived> {
        let round = self.round.clone();
        while let Some(work) = round.take().await {
            let result = self.perform(&round, work).await;
            round.done();
            result?;
        }
        self.sort().await?;
        self.write().await?;
        round.matches.fetch_add(self.matches, Ordering::Relaxed);
        Ok(self.derived)
    }
    async fn perform(&mut self, round: &Round, work: Work) -> io::Result<()> {
        match work {
            Work::Drive {
                join,
                run,
                range,
                blocks,
            } => {
                let mut rows = RunCursor::over(run, range, blocks);
                self.drive(round, join, &mut rows).await
            }
            Work::Probe {
                join,
                group,
                run,
                order,
                range,
                blocks,
            } => {
                let mut rows = RunCursor::over(run, range, blocks);
                self.matching(round, join, 1, &group, &mut rows, order)
                    .await
            }
        }
    }
    async fn drive(&mut self, round: &Round, join: usize, rows: &mut RunCursor) -> io::Result<()> {
        let Join { steps, .. } = &round.joins[join];
        let step = &steps[0];
        let constant = step.pattern(&[Id::MIN; VARIABLES]);
        // bounded: GROUP_ROWS rows with fixed-size bindings.
        let mut group: Vec<Bindings> = Vec::new();
        let mut probe = None;
        while let Some(keys) = rows.next().await? {
            self.matches += keys.len() as u64;
            for key in keys {
                let row = key.triple(Order::Pos);
                let mut bindings = [Id::MIN; VARIABLES];
                let differs = |(bound, term): (&Option<Id>, &Id)| bound.is_some_and(|b| b != *term);
                if constant.iter().zip(&row).any(differs)
                    || !step.bind(&row, &mut bindings)
                    || (!round.hidden.is_empty() && round.hidden.contains(&row))
                {
                    continue;
                }
                let Some(next) = steps.get(1) else {
                    self.derive(round, join, &bindings).await?;
                    continue;
                };
                let wanted = next.pattern(&bindings);
                if probe != Some(wanted) || group.len() == GROUP_ROWS {
                    if !group.is_empty() {
                        self.probe(round, join, 1, &group).await?;
                        group.clear();
                    }
                    probe = Some(wanted);
                }
                group.push(bindings);
            }
        }
        if group.is_empty() {
            return Ok(());
        }
        self.probe(round, join, 1, &group).await
    }
    /// Find the rows of one step for bindings that agree on its bound terms.
    async fn probe(
        &mut self,
        round: &Round,
        join: usize,
        depth: usize,
        group: &[Bindings],
    ) -> io::Result<()> {
        let step = &round.joins[join].steps[depth];
        let pattern = step.pattern(&group[0]);
        for run in round.joins[join].sources[depth].iter() {
            let (order, predicate) = match Order::covering(&pattern) {
                Order::Pso if pattern[2].is_some() => (Order::Pos, None),
                Order::Pso => (Order::Pso, pattern[1]),
                order => (order, None),
            };
            // Most runs have no row of a rare predicate, and then need no copy.
            let of_predicate = Order::Pos.range(&[None, pattern[1], None]);
            if run.covering(&of_predicate).is_empty() {
                continue;
            }
            let predicate = predicate.map(Id::number);
            let run = self.ordered(&round.env, run, order, predicate).await?;
            let range = order.range(&pattern);
            let blocks = run.covering(&range);
            if blocks.is_empty() {
                continue;
            }
            if depth == 1 && blocks.len() > LARGE_PROBE {
                let group = Arc::new(group.to_vec());
                let mut queue = round.queue();
                for start in blocks.clone().step_by(LARGE_PROBE) {
                    queue.push_back(Work::Probe {
                        join,
                        group: group.clone(),
                        run: run.clone(),
                        order,
                        range,
                        blocks: start..blocks.end.min(start + LARGE_PROBE),
                    });
                }
                drop(queue);
                round.idle.notify_waiters();
                continue;
            }
            let mut rows = self.cursor(&run, range);
            let matched = self
                .matching(round, join, depth, group, &mut rows, order)
                .await;
            if self.cursors.len() == CURSORS {
                self.cursors.pop_front();
            }
            self.cursors.push_back((run, rows));
            matched?;
        }
        Ok(())
    }
    /// The copy of a run in another order. The run's own list of copies has a lock,
    /// which every worker would take for every probe.
    async fn ordered(
        &mut self,
        env: &Arc<Env>,
        run: &Arc<Run>,
        order: Order,
        predicate: Option<u64>,
    ) -> io::Result<Arc<Run>> {
        if order == Order::Pos {
            return Ok(run.clone());
        }
        let known = self
            .copies
            .iter()
            .find(|(source, wanted, _)| Arc::ptr_eq(source, run) && *wanted == (order, predicate));
        if let Some((_, _, copy)) = known {
            return Ok(copy.clone());
        }
        let copy = run.ordered(env, order, predicate).await?;
        if self.copies.len() == 4 * CURSORS {
            self.copies.pop_front();
        }
        let wanted = (order, predicate);
        self.copies.push_back((run.clone(), wanted, copy.clone()));
        Ok(copy)
    }
    fn cursor(&mut self, run: &Arc<Run>, range: KeyRange) -> RunCursor {
        let known = self
            .cursors
            .iter()
            .position(|(other, _)| Arc::ptr_eq(other, run));
        match known.and_then(|index| self.cursors.remove(index)) {
            Some((_, mut cursor)) => {
                cursor.restart(range);
                cursor
            }
            None => RunCursor::new(run.clone(), range),
        }
    }
    async fn matching(
        &mut self,
        round: &Round,
        join: usize,
        depth: usize,
        group: &[Bindings],
        rows: &mut RunCursor,
        order: Order,
    ) -> io::Result<()> {
        let steps = &round.joins[join].steps;
        while let Some(keys) = rows.next().await? {
            self.matches += (keys.len() * group.len()) as u64;
            for key in keys {
                let row = key.triple(order);
                if !round.hidden.is_empty() && round.hidden.contains(&row) {
                    continue;
                }
                for bindings in group {
                    let mut bindings = *bindings;
                    if !steps[depth].bind(&row, &mut bindings) {
                        continue;
                    }
                    if depth + 1 == steps.len() {
                        self.derive(round, join, &bindings).await?;
                    } else {
                        Box::pin(self.probe(round, join, depth + 1, &[bindings])).await?;
                    }
                }
            }
        }
        Ok(())
    }
    async fn derive(&mut self, round: &Round, join: usize, bindings: &Bindings) -> io::Result<()> {
        let rule = &round.joins[join].rule;
        let row = |atom: &Atom| atom.map(|operand| operand.value(bindings));
        let triple = row(&rule.head);
        if round.needs_review(&triple) {
            let premises: Vec<_> = rule.body[..rule.premises].iter().map(row).collect();
            let (Some(rule), Some(premises)) = (
                rule.id,
                match premises.as_slice() {
                    [first] => Some(Premises::One(*first)),
                    [first, second] => Some(Premises::Two([*first, *second])),
                    _ => None,
                },
            ) else {
                return Err(io::Error::other("a proof of this form is not supported"));
            };
            if premises.iter().any(|premise| *premise == triple) {
                return Ok(());
            }
            let evidence = Evidence::Rule { rule, premises };
            let stopped = |_| io::Error::other("the round was abandoned");
            return round
                .reviewed
                .send(Inference { triple, evidence })
                .await
                .map_err(stopped);
        }
        let key = Key::new(Order::Pos, triple);
        let slot = &mut self.seen[key.slot(Self::SEEN)];
        if *slot == key {
            return Ok(());
        }
        *slot = key;
        // Reflexive schema facts make many rules restate one of their premises.
        if rule.body.iter().any(|atom| row(atom) == triple) {
            return Ok(());
        }
        self.buffer.push(key);
        if self.buffer.len() >= self.limit {
            self.sort().await?;
            if self.buffer.len() > self.limit / 2 {
                self.write().await?;
            }
        }
        Ok(())
    }
    /// Sort the buffer, without duplicates and, where that is cheap, without the
    /// rows that are known.
    async fn sort(&mut self) -> io::Result<()> {
        self.buffer.sort_unstable();
        self.buffer.dedup();
        let (Some(first), Some(last)) = (self.buffer.first(), self.buffer.last()) else {
            return Ok(());
        };
        let range = KeyRange {
            first: *first,
            last: *last,
        };
        let known = estimate(&self.round.known, &range);
        if known <= 4 * self.buffer.len() as u64 + 64 * 1024 {
            Subtraction::new(&self.round.known, range)
                .retain_new(&mut self.buffer)
                .await?;
        } else {
            self.derived.subtracted = false;
        }
        Ok(())
    }
    async fn write(&mut self) -> io::Result<()> {
        if !self.buffer.is_empty() {
            let mut builder = RunBuilder::new(&self.round.env);
            builder.extend(&self.buffer).await?;
            self.buffer.clear();
            let run = Run::new(builder.finish().await?);
            self.derived.runs.push(Arc::new(run));
        }
        Ok(())
    }
}
