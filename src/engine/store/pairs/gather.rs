//! Collects the facts about the members of lists, on every worker.
use super::{
    super::{
        key::{Key, KeyRange, Order},
        run::{KeyCursor, Keys},
        tasks::Tasks,
    },
    Arc, Env, Id, Listed, OwlPairRule, Row, Rows, View, io,
    repeated::{Members, Repeated},
    rule,
};
use crate::reasoning::{PairName, PairNames};
use sort_governor::ColumnSession;

pub(super) type Session = ColumnSession<Row, 6, Env>;

pub(super) struct Gather<'a> {
    pub env: &'a Arc<Env>,
    pub view: &'a View,
    pub names: PairNames<Id>,
    /// Facts that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub hidden: Arc<[[Id; 3]]>,
}
/// Some facts about one member.
struct Part {
    rows: KeyCursor,
    of: Place,
}
/// A member in its list.
#[derive(Clone, Copy)]
struct Place {
    rule: OwlPairRule,
    head: u64,
    place: u64,
    member: u64,
}
/// Parts that one task reads.
#[derive(Default)]
struct Batch {
    // bounded: `Batch::PARTS`.
    parts: Vec<Part>,
    rows: u64,
}
impl Batch {
    const PARTS: usize = 1024;
    /// Rows of the parts, but for those of the last one.
    const ROWS: u64 = 64 * 1024;

    const fn is_full(&self) -> bool {
        self.parts.len() >= Self::PARTS || self.rows >= Self::ROWS
    }
    async fn read(self, hidden: Arc<[[Id; 3]]>, mut into: Session) -> io::Result<(Session, u64)> {
        let mut count = 0;
        for mut part in self.parts {
            while let Some(keys) = part.rows.next().await? {
                count += keys.len() as u64;
                let keys = keys
                    .iter()
                    .filter(|key| hidden.is_empty() || !hidden.contains(&key.triple(Order::Pos)));
                // bounded: one block of rows.
                let rows: Vec<_> = keys.map(|key| part.of.row(*key)).collect();
                into.extend(&rows).await?;
            }
        }
        into.flush().await?;
        Ok((into, count))
    }
}
impl Place {
    /// What a fact about the member says.
    fn row(&self, key: Key) -> Row {
        let [_, o, s] = key.fields();
        let o = match self.rule {
            OwlPairRule::PrpAdp => o,
            OwlPairRule::CaxAdc => 0,
            OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3 => 1,
        };
        [self.rule as u64, self.head, s, o, self.place, self.member]
    }
}
impl Gather<'_> {
    /// All of them, and how many facts were read.
    pub async fn rows(&self, listed: &Listed, repeated: Repeated) -> io::Result<(Rows, u64)> {
        let mut all: Session = self.env.sort();
        let mut count = 0;
        let empty = all.fork().with_workers(1);
        let runs = self.view.runs();
        let mut batches = Vec::new();
        let mut batch = Batch::default();
        let mut different = Members::new(repeated, self.env);
        let mut members = listed.cursor();
        while let Some(rows) = members.next().await? {
            different.expect(rows).await?;
            for [number, member, head, place] in rows {
                let rule = rule(*number);
                if OwlPairRule::DIFFERENT.contains(&rule) {
                    all.extend(&[[*number, *head, *member, 0, *place, 0]])
                        .await?;
                    different
                        .add([*number, *member, *head, *place], &mut all)
                        .await?;
                }
                let of = Place {
                    rule,
                    head: *head,
                    place: *place,
                    member: *member,
                };
                for run in &runs {
                    for (rows, count) in self.parts(&run.keys, rule, *member) {
                        batch.rows += count;
                        batch.parts.push(Part { rows, of });
                        if batch.is_full() {
                            batches.push(std::mem::take(&mut batch));
                        }
                    }
                }
                if batches.len() >= self.env.budget.workers() {
                    count += self.read(&mut batches, &mut all, &empty).await?;
                }
            }
        }
        batches.push(batch);
        count += self.read(&mut batches, &mut all, &empty).await?;
        different.finish(&mut all).await?;
        Ok((all.finish().await?, count))
    }
    async fn read(
        &self,
        batches: &mut Vec<Batch>,
        all: &mut Session,
        empty: &Session,
    ) -> io::Result<u64> {
        let mut count = 0;
        let read = |batch: Batch| batch.read(self.hidden.clone(), empty.fork());
        let mut tasks = Tasks::new(self.env.budget.workers(), batches.drain(..), read);
        while let Some((part, rows)) = tasks.next().await? {
            all.join(part).await?;
            count += rows;
        }
        Ok(count)
    }
    /// The facts of one run about a member, in parts of about equal size, with their
    /// estimated rows.
    fn parts(&self, keys: &Keys, rule: OwlPairRule, member: u64) -> Vec<(KeyCursor, u64)> {
        let same_as = self.names[PairName::SameAs].number();
        let rdf_type = self.names[PairName::Type].number();
        let range = match rule {
            OwlPairRule::PrpAdp => KeyRange::prefix(&[member]),
            OwlPairRule::CaxAdc => KeyRange::prefix(&[rdf_type, member]),
            // It is the object: what is equal to it comes before it in the list.
            OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3 => KeyRange::prefix(&[same_as, member]),
        };
        let rows = keys.estimate(range);
        if rows == 0 {
            return Vec::new();
        }
        let parts = keys.split(range, Batch::ROWS);
        let each = rows / parts.len().max(1) as u64;
        // bounded: the parts of one member in one run.
        let parts = parts.into_iter();
        parts.map(|part| (keys.range(part), each)).collect()
    }
}
