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
use super::{
    Env,
    batch::Batch,
    key::{Key, KeyRange},
    run::{Run, RunCursor},
    sort::{Sorter, merge},
    texts::{TextReader, Texts},
};
use crate::cli::id::{Id, TermClass};
use std::{
    hash::{BuildHasher, RandomState},
    io,
    sync::{Arc, PoisonError, RwLock},
};

/// The hash of a text, equal only within one process.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct TextHash(u64);
impl TextHash {
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
    /// Another hash, for the second text with this one.
    pub const fn other(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
    const fn tag(self) -> u8 {
        (self.0 >> 56) as u8 | 1
    }
    /// The key of a term in a sorted run of hashes: 40 bits of each hash, and the
    /// ordinal.
    const fn key(self, check: u64, ordinal: u64) -> Key {
        const MASK: u64 = (1 << 40) - 1;
        Key::pack([self.0 & MASK, check & MASK, ordinal])
    }
}

/// An open-addressing table of ordinals with one byte of each hash.
#[derive(Clone)]
struct Table {
    // bounded: the index part of the budget; see `Dictionary::quota`.
    tags: Box<[u8]>,
    ordinals: Box<[u32]>,
    /// The second hash of each term, when the dictionary is external.
    checks: Option<Box<[u64]>>,
    /// Ordinals are stored relative to this one.
    base: u64,
    count: usize,
}
impl Table {
    const SMALLEST: usize = 1 << 10;
    const SLOT_BYTES: u64 = 5;
    const CHECKED_SLOT_BYTES: u64 = 13;
    fn new(slots: usize, base: u64, checked: bool) -> Self {
        Self {
            tags: vec![0; slots].into(),
            ordinals: vec![0; slots].into(),
            checks: checked.then(|| vec![0; slots].into()),
            base,
            count: 0,
        }
    }
    const fn bytes(&self) -> u64 {
        let slot = if self.checks.is_some() {
            Self::CHECKED_SLOT_BYTES
        } else {
            Self::SLOT_BYTES
        };
        self.tags.len() as u64 * slot
    }
    fn is_full(&self) -> bool {
        self.count * 5 >= self.tags.len() * 4
    }
    const fn slot(&self, hash: TextHash) -> usize {
        // Other bits than the tag has.
        hash.0 as usize & (self.tags.len() - 1)
    }
    /// Terms that can still be added.
    const fn room(&self) -> usize {
        (self.tags.len() / 5 * 4).saturating_sub(self.count)
    }
    fn insert(&mut self, hash: TextHash, check: u64, ordinal: u64) {
        let mut slot = self.slot(hash);
        while self.tags[slot] != 0 {
            slot = (slot + 1) & (self.tags.len() - 1);
        }
        self.tags[slot] = hash.tag();
        self.ordinals[slot] = (ordinal - self.base) as u32;
        if let Some(checks) = &mut self.checks {
            checks[slot] = check;
        }
        self.count += 1;
    }
    /// The ordinals of all terms that can have this hash. `check` is used only if the
    /// table has second hashes.
    fn find(&self, hash: TextHash, check: u64) -> impl Iterator<Item = u64> {
        let mut slot = self.slot(hash);
        std::iter::from_fn(move || {
            loop {
                let (tag, at) = (self.tags[slot], slot);
                if tag == 0 {
                    return None;
                }
                slot = (slot + 1) & (self.tags.len() - 1);
                let checked = self.checks.as_ref().is_none_or(|c| c[at] == check);
                if tag == hash.tag() && checked {
                    return Some(self.base + u64::from(self.ordinals[at]));
                }
            }
        })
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
    /// Sorted hashes of all terms that the table does not have.
    frozen: RwLock<Vec<Arc<Run>>>,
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
            frozen: RwLock::default(),
        }
    }
    pub fn hash(&self, text: &str) -> TextHash {
        TextHash::of(&self.hasher, text)
    }
    pub fn hasher(&self) -> RandomState {
        self.hasher.clone()
    }
    fn table(&self) -> Arc<Table> {
        let table = self.table.read().unwrap_or_else(PoisonError::into_inner);
        table.clone()
    }
    fn frozen(&self) -> Vec<Arc<Run>> {
        let frozen = self.frozen.read().unwrap_or_else(PoisonError::into_inner);
        frozen.clone()
    }
    fn check(&self, text: &str) -> u64 {
        self.checker.hash_one(text)
    }
    /// Whether terms are found by their hashes alone.
    pub fn is_external(&self) -> bool {
        self.has_frozen() || self.texts.is_spilled()
    }
    /// New terms that one group of batches may bring.
    pub fn group_terms(&self) -> usize {
        self.external_slots() / 2
    }
    fn external_slots(&self) -> usize {
        let slots = (self.quota() / Table::CHECKED_SLOT_BYTES).max(Table::SMALLEST as u64);
        1 << slots.ilog2()
    }
    fn has_frozen(&self) -> bool {
        let frozen = self.frozen.read().unwrap_or_else(PoisonError::into_inner);
        !frozen.is_empty()
    }
    /// The number of terms.
    pub fn len(&self) -> u64 {
        let table = self.table();
        table.base - 1 + table.count as u64
    }
    /// Bytes of the index: the table, and frozen hashes in memory and on disk.
    pub fn index_bytes(&self) -> [u64; 2] {
        let frozen = self.frozen().iter().map(|run| run.bytes()).sum();
        [self.table().bytes(), frozen]
    }
    fn quota(&self) -> u64 {
        self.env.budget.resident() / 3
    }

    /// Add a term that no part of the dictionary has.
    async fn add(&self, term: NewTerm<'_>) -> io::Result<u64> {
        if self.table().is_full() {
            self.grow().await?;
        }
        self.texts.append(term.text);
        let ordinal = {
            let mut table = self.table.write().unwrap_or_else(PoisonError::into_inner);
            let ordinal = table.base + table.count as u64;
            let check = match &table.checks {
                Some(_) => self.check(term.text),
                None => 0,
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
    async fn grow(&self) -> io::Result<()> {
        let table = self.table();
        let (slots, base, bytes) = (table.tags.len(), table.base, table.bytes());
        if self.is_external() || 2 * bytes > self.quota() {
            drop(table);
            return self.freeze().await;
        }
        let next = base + table.count as u64;
        drop(table);
        // The old table goes first: every hash can be computed again.
        self.replace(Table::new(2, base, false));
        let mut table = Table::new(2 * slots, base, false);
        let mut reader = TextReader::new(&self.texts);
        for ordinal in base..next {
            let hash = self.hash(reader.ordinal(ordinal).await?);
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
    async fn freeze(&self) -> io::Result<()> {
        let table = self.table();
        let (base, next) = (table.base, table.base + table.count as u64);
        drop(table);
        self.env.budget.expect(0);
        self.replace(Table::new(2, next, true));
        if base < next {
            let mut reader = TextReader::new(&self.texts);
            let mut sorter = Sorter::new(&self.env);
            for ordinal in base..next {
                let text = reader.ordinal(ordinal).await?;
                let key = self.hash(text).key(self.check(text), ordinal);
                sorter.extend([key].into_iter()).await?;
            }
            let mut frozen = self.frozen();
            frozen.push(Arc::new(sorter.finish(&[]).await?));
            // Keep the runs few; each lookup reads all of them.
            while let [.., a, b] = frozen.as_slice()
                && a.rows < 2 * b.rows
            {
                let pair = frozen.split_off(frozen.len() - 2);
                frozen.push(Arc::new(merge(&self.env, pair, &[]).await?));
            }
            *self.frozen.write().unwrap_or_else(PoisonError::into_inner) = frozen;
        }
        self.replace(Table::new(self.external_slots(), next, true));
        Ok(())
    }

    /// The identifiers of the terms of each batch, of which new ones are added in
    /// their order. One caller at a time.
    pub async fn resolve(self: &Arc<Self>, batches: &[Arc<Batch>]) -> io::Result<Vec<Vec<Id>>> {
        /// Terms that are worth a task of their own.
        const PART: usize = 1024;
        let mut frozen: Vec<_> = batches.iter().map(|b| vec![0; b.len()]).collect();
        if self.is_external() {
            // The table must take every new term of the group: a term that moved to a
            // run after the pass over the runs would not be found.
            let terms: usize = batches.iter().map(|batch| batch.len()).sum();
            let table = self.table();
            let (checked, room) = (table.checks.is_some(), table.room());
            drop(table);
            if !checked || room < terms {
                self.freeze().await?;
            }
            self.find_frozen(batches, &mut frozen).await?;
        }
        let mut all = Vec::with_capacity(batches.len());
        for (batch, known) in batches.iter().zip(frozen) {
            // Look up in parallel, and then add what is missing in one order.
            let count = batch.len();
            let part = count.div_ceil(self.env.budget.workers()).max(PART);
            let mut tasks = Vec::new();
            for start in (0..count).step_by(part) {
                let found = known[start..count.min(start + part)].to_vec();
                tasks.push(tokio::spawn(self.clone().find(batch.clone(), start, found)));
            }
            // Adding can replace the table, so every lookup ends first.
            let mut found = Vec::with_capacity(count);
            for task in tasks {
                found.extend(task.await.map_err(io::Error::other)??);
            }
            let mut ids = Vec::with_capacity(count);
            for (index, ordinal) in found.into_iter().enumerate() {
                let term = batch.term(index);
                let ordinal = match ordinal {
                    0 => self.add(term).await?,
                    known => known,
                };
                ids.push(Self::identifier(ordinal, term.class)?);
            }
            all.push(ids);
        }
        Ok(all)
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
            if table.checks.is_some() {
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
    /// Find terms in the frozen runs by one forward pass over each.
    async fn find_frozen(&self, batches: &[Arc<Batch>], known: &mut [Vec<u64>]) -> io::Result<()> {
        // bounded: one entry per term of a bounded group of batches.
        let mut wanted: Vec<(Key, u32, u32)> = Vec::new();
        for (number, batch) in batches.iter().enumerate() {
            wanted.extend((0..batch.len()).map(|index| {
                let term = batch.term(index);
                let key = term.hash.key(self.check(term.text), 0);
                (key, number as u32, index as u32)
            }));
        }
        wanted.sort_unstable();
        let part = wanted.len().div_ceil(self.env.budget.workers()).max(1024);
        let mut parts = Vec::new();
        while !wanted.is_empty() {
            parts.push(Arc::new(
                wanted.split_off(wanted.len().saturating_sub(part)),
            ));
        }
        for run in self.frozen() {
            let mut tasks = Vec::new();
            for part in &parts {
                let (part, run) = (part.clone(), run.clone());
                tasks.push(tokio::spawn(async move {
                    let mut found = Vec::new();
                    let mut cursor = RunCursor::new(run, KeyRange::ALL);
                    for (key, batch, index) in part.iter() {
                        if !cursor.seek(*key).await? {
                            break;
                        }
                        let ([a, b, ordinal], [x, y, _]) =
                            (cursor.rest()[0].fields(), key.fields());
                        if (a, b) == (x, y) {
                            found.push((*batch, *index, ordinal));
                        }
                    }
                    Ok::<_, io::Error>(found)
                }));
            }
            for task in tasks {
                for (batch, index, ordinal) in task.await.map_err(io::Error::other)?? {
                    known[batch as usize][index as usize] = ordinal;
                }
            }
        }
        Ok(())
    }
    fn identifier(ordinal: u64, class: TermClass) -> io::Result<Id> {
        Id::new(ordinal, class).ok_or_else(|| io::Error::other("term identifier overflow"))
    }
}
