//! Writes the facts of every member of each class.
use super::{
    super::{
        Env,
        derive::Bounds,
        emit::{Emission, Emitted, Formatter},
        key::{Key, KeyRange},
        relation::View,
        run::Keys,
        service::Handle,
        tasks::Tasks,
        writer::Writer,
    },
    Classes, Pairs,
    forest::IdMap,
};
use crate::cli::id::GraphId;
use sort_governor::{ColumnCursor, ColumnDifference};
use std::{io, sync::Arc};

/// The rows of a graph over representatives, on their way to the output.
#[derive(Clone)]
pub(in crate::cli::store) struct Expansion {
    handle: Handle,
    emission: Emission,
    writer: Writer,
    /// The members of each class with more than one, after their representative.
    members: Pairs,
    /// Rows that were written before.
    // bounded: some for each power of four of the rows.
    asserted: Arc<[Keys]>,
}
impl Expansion {
    /// Rows that one task reads.
    const PART: u64 = 64 * 1024;

    pub async fn new(handle: Handle, graph: GraphId, classes: &Classes) -> io::Result<Self> {
        let (emission, writer) = handle.0.inferred(graph.name());
        let writer = writer.clone();
        let members = classes.members(&handle.0.env).await?;
        Ok(Self {
            emission,
            writer,
            members,
            asserted: classes.asserted.clone(),
            handle,
        })
    }
    fn env(&self) -> &Arc<Env> {
        &self.handle.0.env
    }
    /// Rows that one task expands and sorts together.
    fn batch(&self) -> usize {
        self.env().budget.sorted_rows() / 8
    }
    /// Write every inferred row, on every worker and in any order. A row is counted
    /// before it is written, so the limit of inferred rows ends the run with a part of
    /// them in the output.
    pub async fn write(self, view: &View) -> io::Result<()> {
        let workers = self.env().budget.workers();
        let parts = view.runs().into_iter().flat_map(|run| {
            let parts = run.keys.split(.., Self::PART).into_iter();
            parts.map(move |part| (run.keys.clone(), part))
        });
        let read = |(keys, part)| self.clone().part(keys, part);
        let mut tasks = Tasks::new(workers, parts, read);
        while let Some(emitted) = tasks.next().await? {
            self.handle.0.emitted(&emitted);
        }
        Ok(())
    }
    async fn part(self, keys: Keys, part: Bounds) -> io::Result<Emitted> {
        let mut sink = Sink {
            limit: self.batch(),
            rows: Vec::new(),
            formatter: self.emission.clone().formatter(self.writer.clone()),
            expansion: &self,
        };
        let mut rows = keys.range(part);
        while let Some(found) = rows.fill().await? {
            let count = found.len().min(self.batch());
            if self.members.is_empty() {
                sink.extend(&found[..count]).await?;
            } else {
                let groups = Groups::load(&self.members, &found[..count], self.batch()).await?;
                for key in &found[..count] {
                    groups.expand(*key, &mut sink).await?;
                }
            }
            rows.consume(count);
        }
        sink.flush().await?;
        sink.formatter.finish().await
    }
}

/// Collects rows, and writes those that are not in the input.
struct Sink<'a> {
    expansion: &'a Expansion,
    formatter: Formatter,
    // bounded: `limit` rows.
    rows: Vec<Key>,
    limit: usize,
}
impl Sink<'_> {
    async fn extend(&mut self, mut rows: &[Key]) -> io::Result<()> {
        while !rows.is_empty() {
            let count = rows.len().min(self.limit - self.rows.len());
            self.rows.extend_from_slice(&rows[..count]);
            rows = &rows[count..];
            if self.rows.len() == self.limit {
                self.flush().await?;
            }
        }
        Ok(())
    }
    async fn flush(&mut self) -> io::Result<()> {
        self.rows.sort_unstable();
        let (Some(first), Some(last)) = (self.rows.first(), self.rows.last()) else {
            return Ok(());
        };
        let (first, last) = (*first, *last);
        let mut known = ColumnDifference::new(&self.expansion.asserted, KeyRange { first, last });
        known.retain_others(&mut self.rows).await?;
        let shared = &self.expansion.handle.0;
        shared.count_inferred(self.rows.len() as u64, 0)?;
        self.formatter.rows(&self.rows).await?;
        self.rows.clear();
        Ok(())
    }
}

/// The members of a class, for the rows of one batch.
#[derive(Clone, Copy)]
enum Group {
    /// The place of the members in memory.
    Few(usize, usize),
    /// There was no room.
    Many,
}
struct Groups<'a> {
    members: &'a Pairs,
    // bounded: three for each row of the batch.
    known: IdMap<Group>,
    // bounded: `limit` terms.
    terms: Vec<u64>,
}
impl<'a> Groups<'a> {
    /// Find the classes of the terms of some rows, in one pass over all members.
    async fn load(members: &'a Pairs, rows: &[Key], limit: usize) -> io::Result<Groups<'a>> {
        // bounded: three for each row of the batch.
        let mut wanted: Vec<u64> = rows.iter().flat_map(|key| key.fields()).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let mut groups = Self {
            members,
            known: IdMap::default(),
            terms: Vec::new(),
        };
        let mut cursor = members.cursor();
        for class in wanted {
            let Some(found) = cursor.seek(&[class, 0]).await? else {
                break;
            };
            if found[0][0] == class {
                let group = groups.read(&mut cursor, class, limit).await?;
                groups.known.insert(class, group);
            }
        }
        Ok(groups)
    }
    async fn read(
        &mut self,
        cursor: &mut ColumnCursor<[u64; 2], 2, Env>,
        class: u64,
        limit: usize,
    ) -> io::Result<Group> {
        let start = self.terms.len();
        while let Some(found) = cursor.fill().await? {
            let mine = found.partition_point(|[known, _]| *known == class);
            if self.terms.len() + mine > limit {
                self.terms.truncate(start);
                return Ok(Group::Many);
            }
            self.terms
                .extend(found[..mine].iter().map(|[_, term]| *term));
            let ended = mine < found.len();
            cursor.consume(mine);
            if ended {
                break;
            }
        }
        Ok(Group::Few(start, self.terms.len()))
    }
    fn members(&self, term: u64) -> Members<'_> {
        match self.known.get(&term) {
            None => Members::One([term], false),
            Some(Group::Few(start, end)) => Members::Few(&self.terms[*start..*end]),
            Some(Group::Many) => Members::Many {
                rows: Box::new(self.members.range([term, 0]..=[term, u64::MAX])),
                terms: Vec::new(),
            },
        }
    }
    /// The rows with every combination of members.
    async fn expand(&self, key: Key, sink: &mut Sink<'_>) -> io::Result<()> {
        let fields = key.fields();
        if fields.iter().all(|term| !self.known.contains_key(term)) {
            return sink.extend(&[key]).await;
        }
        let [p, o, s] = fields;
        // bounded: one block of members.
        let mut rows = Vec::new();
        let mut predicates = self.members(p);
        while let Some(predicates) = predicates.next().await? {
            for p in predicates {
                let mut objects = self.members(o);
                while let Some(objects) = objects.next().await? {
                    for o in objects {
                        let mut subjects = self.members(s);
                        while let Some(subjects) = subjects.next().await? {
                            rows.extend(subjects.iter().map(|s| Key::pack([*p, *o, *s])));
                            sink.extend(&rows).await?;
                            rows.clear();
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
/// The members of one class, some at a time.
enum Members<'a> {
    /// A term that is alone, and whether it was returned.
    One([u64; 1], bool),
    Few(&'a [u64]),
    Many {
        rows: Box<ColumnCursor<[u64; 2], 2, Env>>,
        // bounded: one block of rows.
        terms: Vec<u64>,
    },
}
impl Members<'_> {
    async fn next(&mut self) -> io::Result<Option<&[u64]>> {
        Ok(match self {
            Self::One(term, done) => (!std::mem::replace(done, true)).then_some(term),
            Self::Few(terms) => Some(std::mem::take(terms)).filter(|terms| !terms.is_empty()),
            Self::Many { rows, terms } => {
                let Some(rows) = rows.next().await? else {
                    return Ok(None);
                };
                terms.clear();
                terms.extend(rows.iter().map(|[_, term]| *term));
                Some(terms)
            }
        })
    }
}
