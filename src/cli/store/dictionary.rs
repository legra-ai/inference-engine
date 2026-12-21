//! From term texts to identifiers.
//!
//! A hash table finds the terms that were added last. It holds no text: a match of
//! its tag is checked against the stored text. When the table has taken its part of
//! the budget, its entries become a sorted run of hashes, which can go to disk, and
//! a new table starts. Batches of terms are then looked up in those runs by merging.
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
    hash::RandomState,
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
    /// The key of a term in a sorted run of hashes: 48 bits of the hash, which do
    /// not include the tag, and the ordinal.
    const fn key(self, ordinal: u64) -> Key {
        Key::pack([(self.0 >> 24) & 0xff_ffff, self.0 & 0xff_ffff, ordinal])
    }
    const fn range(self) -> KeyRange {
        KeyRange {
            first: self.key(0),
            last: self.key((1 << 40) - 1),
        }
    }
}

/// An open-addressing table of ordinals with one byte of each hash.
#[derive(Clone)]
struct Table {
    // bounded: the index part of the budget; see `Dictionary::quota`.
    tags: Box<[u8]>,
    ordinals: Box<[u32]>,
    /// Ordinals are stored relative to this one.
    base: u64,
    count: usize,
}
impl Table {
    const SMALLEST: usize = 1 << 10;
    const SLOT_BYTES: u64 = 5;
    fn new(slots: usize, base: u64) -> Self {
        Self {
            tags: vec![0; slots].into(),
            ordinals: vec![0; slots].into(),
            base,
            count: 0,
        }
    }
    const fn bytes(&self) -> u64 {
        self.tags.len() as u64 * Self::SLOT_BYTES
    }
    fn is_full(&self) -> bool {
        self.count * 5 >= self.tags.len() * 4
    }
    const fn slot(&self, hash: TextHash) -> usize {
        // Other bits than the tag has.
        hash.0 as usize & (self.tags.len() - 1)
    }
    fn insert(&mut self, hash: TextHash, ordinal: u64) {
        let mut slot = self.slot(hash);
        while self.tags[slot] != 0 {
            slot = (slot + 1) & (self.tags.len() - 1);
        }
        self.tags[slot] = hash.tag();
        self.ordinals[slot] = (ordinal - self.base) as u32;
        self.count += 1;
    }
    /// The ordinals of all terms that can have this hash.
    fn find(&self, hash: TextHash) -> impl Iterator<Item = u64> {
        let mut slot = self.slot(hash);
        std::iter::from_fn(move || {
            loop {
                let (tag, at) = (self.tags[slot], slot);
                if tag == 0 {
                    return None;
                }
                slot = (slot + 1) & (self.tags.len() - 1);
                if tag == hash.tag() {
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
    pub texts: Arc<Texts>,
    /// Lookups keep the table that they started with; additions come after them.
    table: RwLock<Arc<Table>>,
    /// Sorted hashes of all terms that the table does not have.
    frozen: RwLock<Vec<Arc<Run>>>,
}
impl Dictionary {
    pub fn new(env: &Arc<Env>) -> Self {
        let table = Table::new(Table::SMALLEST, 1);
        env.budget.hold(table.bytes());
        Self {
            env: env.clone(),
            hasher: RandomState::new(),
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
    pub fn has_frozen(&self) -> bool {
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

    /// The ordinal of a term that was added since the last freeze.
    async fn find_recent(
        table: &Table,
        reader: &mut TextReader,
        hash: TextHash,
        text: &str,
    ) -> io::Result<Option<u64>> {
        let mut skipped = 0;
        loop {
            // One candidate at a time: nearly always the first one is right.
            let Some(ordinal) = table.find(hash).nth(skipped) else {
                return Ok(None);
            };
            if reader.bytes(ordinal).await? == text.as_bytes() {
                return Ok(Some(ordinal));
            }
            skipped += 1;
        }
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
            // No lookup is active, so nothing is copied.
            Arc::make_mut(&mut table).insert(term.hash, ordinal);
            ordinal
        };
        if ordinal.is_multiple_of(256) {
            self.texts.seal().await?;
        }
        Ok(ordinal)
    }
    async fn grow(&self) -> io::Result<()> {
        let (slots, base, count, bytes) = {
            let table = self.table();
            (
                table.tags.len(),
                table.base,
                table.count as u64,
                table.bytes(),
            )
        };
        let next = base + count;
        let mut reader = TextReader::new(&self.texts);
        let table = if 2 * bytes <= self.quota() {
            // The old table goes first: every hash can be computed again.
            let old = std::mem::replace(
                &mut *self.table.write().unwrap_or_else(PoisonError::into_inner),
                Arc::new(Table::new(2, base)),
            );
            drop(old);
            self.env.budget.release(bytes);
            let table = Table::new(2 * slots, base);
            self.env.budget.hold(table.bytes());
            self.env.budget.expect(table.bytes());
            let mut table = table;
            for ordinal in base..next {
                let hash = self.hash(reader.ordinal(ordinal).await?);
                table.insert(hash, ordinal);
            }
            table
        } else {
            let mut sorter = Sorter::new(&self.env);
            for ordinal in base..next {
                let hash = self.hash(reader.ordinal(ordinal).await?);
                sorter.extend([hash.key(ordinal)].into_iter()).await?;
            }
            let run = Arc::new(sorter.finish(&[]).await?);
            let mut frozen = self.frozen();
            frozen.push(run);
            // Keep the runs few; each lookup reads all of them.
            while let [.., a, b] = frozen.as_slice()
                && a.rows < 2 * b.rows
            {
                let pair = frozen.split_off(frozen.len() - 2);
                frozen.push(Arc::new(merge(&self.env, pair, &[]).await?));
            }
            *self.frozen.write().unwrap_or_else(PoisonError::into_inner) = frozen;
            self.env.budget.expect(0);
            Table::new(slots, next)
        };
        *self.table.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(table);
        Ok(())
    }

    /// The identifiers of the terms of a batch, of which new ones are added in their
    /// order. One caller at a time.
    pub async fn resolve(self: &Arc<Self>, batch: &Arc<Batch>) -> io::Result<Vec<Id>> {
        /// Terms that are worth a task of their own.
        const PART: usize = 1024;
        let count = batch.len();
        let mut known = vec![0; count];
        if self.has_frozen() {
            self.find_frozen(batch, &mut known).await?;
        }
        // Look up in parallel, and then add what is missing in one order.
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
        Ok(ids)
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
            if *ordinal == 0 {
                let term = batch.term(start + index);
                let found = Self::find_recent(&table, &mut reader, term.hash, term.text).await?;
                *ordinal = found.unwrap_or(0);
            }
        }
        Ok(known)
    }
    fn identifier(ordinal: u64, class: TermClass) -> io::Result<Id> {
        Id::new(ordinal, class).ok_or_else(|| io::Error::other("term identifier overflow"))
    }
    /// Find terms in the frozen runs by one forward pass over each.
    async fn find_frozen(&self, batch: &Batch, known: &mut [u64]) -> io::Result<()> {
        // bounded: one entry per term of a bounded batch.
        let mut wanted: Vec<_> = (0..batch.len()).collect();
        wanted.sort_unstable_by_key(|index| batch.term(*index).hash.key(0));
        let runs = self.frozen();
        let parts = self.env.budget.workers();
        let mut reader = TextReader::new(&self.texts);
        for run in runs {
            // Read in parallel, then check the few candidates in order.
            let mut tasks = Vec::new();
            for part in wanted.chunks(wanted.len().div_ceil(parts).max(1024)) {
                // bounded: as above.
                let ranges: Vec<_> = part
                    .iter()
                    .map(|i| (*i, batch.term(*i).hash.range()))
                    .collect();
                let run = run.clone();
                tasks.push(tokio::spawn(async move {
                    let mut found = Vec::new();
                    let mut cursor = RunCursor::new(run, KeyRange::ALL);
                    for (index, range) in ranges {
                        if !cursor.seek(range.first).await? {
                            break;
                        }
                        // Equal hashes can continue in the next block, which is so
                        // rare that a term is then looked up again below.
                        let equal = cursor.rest().iter().take_while(|key| **key <= range.last);
                        found.extend(equal.map(|key| (index, key.fields()[2])));
                    }
                    Ok::<_, io::Error>(found)
                }));
            }
            for task in tasks {
                for (index, ordinal) in task.await.map_err(io::Error::other)?? {
                    if known[index] == 0
                        && reader.bytes(ordinal).await? == batch.term(index).text.as_bytes()
                    {
                        known[index] = ordinal;
                    }
                }
            }
        }
        Ok(())
    }
}
