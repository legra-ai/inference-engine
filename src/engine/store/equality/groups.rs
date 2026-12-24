//! The rows that one row over representatives stands for.
use super::{
    super::{Env, key::Key},
    Pairs,
    expand::Sink,
    forest::IdMap,
};
use sort_governor::ColumnCursor;
use std::io;

/// The members of a class, for the rows of one batch.
#[derive(Clone, Copy)]
enum Group {
    /// The place of the members in memory.
    Few(usize, usize),
    /// There was no room.
    Many,
}
pub(super) struct Groups<'a> {
    members: &'a Pairs,
    // bounded: three for each row of the batch.
    known: IdMap<Group>,
    // bounded: `limit` terms.
    terms: Vec<u64>,
}
impl<'a> Groups<'a> {
    /// Find the classes of the terms of some rows, in one pass over all members.
    pub async fn load(members: &'a Pairs, rows: &[Key], limit: usize) -> io::Result<Groups<'a>> {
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
    pub async fn expand(&self, key: Key, sink: &mut Sink<'_>) -> io::Result<()> {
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
