//! From term texts to identifiers.
//!
//! A hash table finds the terms that were added last. It holds no text: a match of
//! its tag is checked against the stored text. When the table has taken its part of
//! the budget, its entries become a sorted run of hashes, which can go to disk, and
//! a new table starts. Batches of terms are then looked up in those runs by merging.
//!
//! From the moment that some text is on disk the dictionary is *external*. Reading
//! texts to check matches would then be a random read per term, so 80 bits or more of
//! two keyed hashes decide instead, and many batches share one pass over the runs.
mod frozen;
mod table;
use super::{
    Env,
    batch::Batch,
    tasks::Running,
    texts::{TextReader, Texts},
};
use crate::engine::id::{Id, TermClass};
use frozen::{HashRow, Hashes};
use sort_governor::ColumnSession;
use std::{
    hash::{BuildHasher, RandomState},
    io,
    sync::{Arc, PoisonError, RwLock},
};
use table::Table;

/// The hash of a text, equal only within one process.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct TextHash(u64);
impl TextHash {
    pub fn of(hasher: &RandomState, text: &str) -> Self {
        // SipHash: input cannot choose colliding texts.
        Self(hasher.hash_one(text))
    }
    /// Another hash, for the second text with this one.
    pub const fn other(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
    /// What the table keeps of a hash; no slot in use has 0.
    const fn tag(self) -> u8 {
        (self.0 >> 56) as u8 | 1
    }
}

/// A term to look up or add.
#[derive(Clone, Copy)]
pub(super) struct NewTerm<'a> {
    pub hash: TextHash,
    pub class: TermClass,
    pub text: &'a str,
}

pub(super) struct Dictionary {
    env: Arc<Env>,
    hasher: RandomState,
    /// Keys the second hash.
    checker: RandomState,
    pub texts: Arc<Texts>,
    /// Lookups keep the table that they started with; additions come after them.
    table: RwLock<Arc<Table>>,
    /// Sorted hashes of all terms that the table does not have. Whoever has it can
    /// add terms.
    frozen: tokio::sync::Mutex<Hashes>,
}
impl Dictionary {
    pub fn new(env: &Arc<Env>) -> Self {
        let table = Table::new(Table::SMALLEST, 1, false);
        env.budget.hold(table.bytes());
        Self {
            env: env.clone(),
            hasher: RandomState::new(),
            checker: RandomState::new(),
            texts: Arc::new(Texts::new(env)),
            table: RwLock::new(Arc::new(table)),
            frozen: tokio::sync::Mutex::default(),
        }
    }
    pub fn hasher(&self) -> RandomState {
        self.hasher.clone()
    }
    fn table(&self) -> Arc<Table> {
        let table = self.table.read().unwrap_or_else(PoisonError::into_inner);
        table.clone()
    }
    fn check(&self, text: &str) -> u64 {
        self.checker.hash_one(text)
    }
    /// Whether terms are found by their hashes alone.
    pub fn is_external(&self) -> bool {
        self.table().is_checked() || self.texts.is_spilled()
    }
    /// New terms that one group of batches may bring.
    pub fn group_terms(&self) -> usize {
        self.external_slots() / 2
    }
    fn external_slots(&self) -> usize {
        let slots = (self.quota() / Table::CHECKED_SLOT_BYTES).max(Table::SMALLEST as u64);
        1 << slots.ilog2()
    }
    fn quota(&self) -> u64 {
        self.env.budget.resident() / 3
    }

    /// Add a term that no part of the dictionary has.
    async fn add(&self, hashes: &mut Hashes, term: NewTerm<'_>) -> io::Result<u64> {
        if self.table().is_full() {
            self.grow(hashes).await?;
        }
        self.texts.append(term.text);
        let ordinal = {
            let mut table = self.table.write().unwrap_or_else(PoisonError::into_inner);
            let ordinal = table.next();
            let check = if table.is_checked() {
                self.check(term.text)
            } else {
                0
            };
            // No lookup is active, so nothing is copied.
            Arc::make_mut(&mut table).insert(term.hash, check, ordinal);
            ordinal
        };
        if ordinal.is_multiple_of(256) {
            self.texts.seal().await?;
        }
        Ok(ordinal)
    }
    async fn grow(&self, hashes: &mut Hashes) -> io::Result<()> {
        let table = self.table();
        let (slots, base, next, bytes) = (table.slots(), table.base, table.next(), table.bytes());
        drop(table);
        if self.is_external() || 2 * bytes > self.quota() {
            return self.freeze(hashes, self.external_slots()).await;
        }
        // The old table goes first: every hash can be computed again.
        self.replace(Table::new(2, base, false));
        let mut table = Table::new(2 * slots, base, false);
        let mut reader = TextReader::new(&self.texts);
        for ordinal in base..next {
            let hash = TextHash::of(&self.hasher, reader.ordinal(ordinal).await?);
            table.insert(hash, 0, ordinal);
        }
        self.env.budget.expect(table.bytes());
        self.replace(table);
        Ok(())
    }
    fn replace(&self, table: Table) {
        self.env.budget.hold(table.bytes());
        let mut current = self.table.write().unwrap_or_else(PoisonError::into_inner);
        let old = std::mem::replace(&mut *current, Arc::new(table));
        self.env.budget.release(old.bytes());
    }
    /// Move the terms of the table to a sorted run, and start an empty table.
    async fn freeze(&self, hashes: &mut Hashes, slots: usize) -> io::Result<()> {
        let table = self.table();
        let (base, next) = (table.base, table.next());
        drop(table);
        self.env.budget.expect(0);
        self.replace(Table::new(2, next, true));
        let mut session: ColumnSession<HashRow, 3, Env> = self.env.sort();
        let mut reader = TextReader::new(&self.texts);
        for ordinal in base..next {
            let text = reader.ordinal(ordinal).await?;
            let row = TextHash::of(&self.hasher, text).row(self.check(text), ordinal);
            session.extend(&[row]).await?;
        }
        hashes.push(&self.env, session.finish().await?).await?;
        self.replace(Table::new(slots, next, true));
        Ok(())
    }

    /// The identifiers of the terms of each batch, of which new ones are added in
    /// their order, and the ordinal of the first new one.
    pub async fn resolve(
        self: &Arc<Self>,
        batches: &[Arc<Batch>],
    ) -> io::Result<(Vec<Vec<Id>>, u64)> {
        let mut hashes = self.frozen.lock().await;
        let first = self.table().next();
        let known = if self.is_external() {
            // The table must take every new term of the group: a term that moved to a
            // run after the pass over the runs would not be found.
            let terms: usize = batches.iter().map(|batch| batch.len()).sum();
            let table = self.table();
            let fits = table.is_checked() && table.room() >= terms;
            drop(table);
            if !fits {
                let needed = (terms * 2).next_power_of_two().max(self.external_slots());
                self.freeze(&mut hashes, needed).await?;
            }
            self.find_frozen(batches, hashes.runs()).await?
        } else {
            batches.iter().map(|batch| vec![0; batch.len()]).collect()
        };
        let mut all = Vec::with_capacity(batches.len());
        for (batch, known) in batches.iter().zip(known) {
            let found = self.find_all(batch, &known).await?;
            let mut ids = Vec::with_capacity(found.len());
            for (index, ordinal) in found.into_iter().enumerate() {
                let term = batch.term(index);
                let ordinal = match ordinal {
                    0 => self.add(&mut hashes, term).await?,
                    known => known,
                };
                let id = Id::new(ordinal, term.class);
                ids.push(id.ok_or_else(|| io::Error::other("term identifier overflow"))?);
            }
            all.push(ids);
        }
        Ok((all, first))
    }
    /// The identifiers of the terms of a batch that the dictionary has. It adds none.
    #[cfg_attr(not(test), expect(dead_code, reason = "no command validates yet"))]
    pub async fn known(self: &Arc<Self>, batch: &Arc<Batch>) -> io::Result<Vec<Option<Id>>> {
        let hashes = self.frozen.lock().await;
        let frozen = if self.is_external() {
            let batches = std::slice::from_ref(batch);
            let mut found = self.find_frozen(batches, hashes.runs()).await?;
            found.swap_remove(0)
        } else {
            vec![0; batch.len()]
        };
        let found = self.find_all(batch, &frozen).await?.into_iter().enumerate();
        let ids = found.map(|(index, ordinal)| {
            // No term has the ordinal 0.
            (ordinal != 0).then(|| Id::new(ordinal, batch.term(index).class))?
        });
        Ok(ids.collect())
    }
    /// Look the terms of a batch up in the table, on every worker. Adding can replace
    /// the table, so every lookup ends first.
    async fn find_all(self: &Arc<Self>, batch: &Arc<Batch>, known: &[u64]) -> io::Result<Vec<u64>> {
        /// Terms that are worth a task of their own.
        const PART: usize = 1024;
        let count = known.len();
        let part = count.div_ceil(self.env.budget.workers()).max(PART);
        if part >= count {
            return self.clone().find(batch.clone(), 0, known.to_vec()).await;
        }
        let mut tasks = Vec::new();
        for (number, known) in known.chunks(part).enumerate() {
            let find = self
                .clone()
                .find(batch.clone(), number * part, known.to_vec());
            tasks.push(Running(tokio::spawn(find)));
        }
        let mut found = Vec::with_capacity(count);
        for task in tasks {
            found.extend(task.end().await?);
        }
        Ok(found)
    }
    async fn find(
        self: Arc<Self>,
        batch: Arc<Batch>,
        start: usize,
        mut known: Vec<u64>,
    ) -> io::Result<Vec<u64>> {
        let mut reader = TextReader::new(&self.texts);
        let table = self.table();
        for (index, ordinal) in known.iter_mut().enumerate() {
            if *ordinal != 0 {
                continue;
            }
            let term = batch.term(start + index);
            if table.is_checked() {
                let mut found = table.find(term.hash, self.check(term.text));
                *ordinal = found.next().unwrap_or(0);
                continue;
            }
            let mut skipped = 0;
            // One candidate at a time: nearly always the first one is right.
            while let Some(candidate) = table.find(term.hash, 0).nth(skipped) {
                if reader.bytes(candidate).await? == term.text.as_bytes() {
                    *ordinal = candidate;
                    break;
                }
                skipped += 1;
            }
        }
        Ok(known)
    }
}
