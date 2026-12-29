//! Groups of members of a key that have the same members, of which one is enough.
use super::{super::Env, keys::Members};
use sort_governor::{ColumnCursor, ColumnRow, ColumnRun, ColumnSession};
use std::{io, sync::Arc};

/// The place of a key in its batch, a hash of the members of a group, the group and a
/// member.
type Hashed = ColumnRun<[u64; 4], 4, Env>;
/// The same without the member.
type HashedGroups = ColumnRun<[u64; 3], 3, Env>;

/// Leaves out each group with the same members as another group of the same key. Such groups
/// divide in the same way later on, and give the same pairs of members.
///
/// The hash only brings groups together. Which of them are the same is decided by all of
/// their members. Two cursors read these, one group apart, so the size of a group does not
/// matter.
pub(super) struct Alike<'a> {
    pub env: &'a Arc<Env>,
}
impl Alike<'_> {
    pub async fn merged(&self, groups: &Members) -> io::Result<Members> {
        let hashed = self.hashed(groups).await?;
        let again = self.again(&hashed).await?;
        if again.is_empty() {
            return Ok(groups.clone());
        }
        let mut kept = self.env.sort();
        let mut again = again.cursor();
        let mut rows = hashed.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[2] == b[2]) {
                let [key, hash, group, _] = rows[0];
                let next = again.seek(&[key, hash, group]).await?;
                if next.is_some_and(|rows| rows[0] == [key, hash, group]) {
                    continue;
                }
                let rows = rows.iter().map(|[key, _, group, m]| [*key, *m, *group]);
                // bounded: one block of rows.
                kept.extend(&rows.collect::<Vec<_>>()).await?;
            }
        }
        Ok(kept.finish().await?)
    }
    async fn hashed(&self, groups: &Members) -> io::Result<Hashed> {
        let mut by_group: ColumnSession<[u64; 3], 3, Env> = self.env.sort();
        let mut rows = groups.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|[key, m, group]| [*group, *m, *key]);
            // bounded: one block of rows.
            by_group.extend(&rows.collect::<Vec<_>>()).await?;
        }
        let by_group = by_group.finish().await?;
        let mut hashed: ColumnSession<[u64; 4], 4, Env> = self.env.sort();
        let [mut ahead, mut behind] = [(); 2].map(|()| Grouped::new(&by_group, 0));
        while ahead.turn().await?.is_some() {
            let mut hash = 0;
            while let Some([_, member, _]) = ahead.next().await? {
                hash = mixed(hash ^ member);
            }
            behind.turn().await?;
            while let Some([group, member, key]) = behind.next().await? {
                hashed.extend(&[[key, hash, group, member]]).await?;
            }
        }
        Ok(hashed.finish().await?)
    }
    /// The groups with the same members as the one before.
    async fn again(&self, hashed: &Hashed) -> io::Result<HashedGroups> {
        let mut again: ColumnSession<[u64; 3], 3, Env> = self.env.sort_few();
        let [mut ahead, mut behind] = [(); 2].map(|()| Grouped::new(hashed, 2));
        let mut last: Option<[u64; 4]> = None;
        while let Some(first) = ahead.turn().await? {
            let Some(before) = last.replace(first) else {
                while ahead.next().await?.is_some() {}
                continue;
            };
            behind.turn().await?;
            let mut same = before[..2] == first[..2];
            loop {
                let members = [ahead.next().await?, behind.next().await?];
                if members == [None, None] {
                    break;
                }
                let [one, other] = members.map(|row| row.map(|row| row[3]));
                same &= one == other;
            }
            if same {
                let [key, hash, group, _] = first;
                again.extend(&[[key, hash, group]]).await?;
            }
        }
        Ok(again.finish().await?)
    }
}
/// Spreads a number over all bits.
const fn mixed(number: u64) -> u64 {
    let mixed = (number ^ (number >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// Reads rows, one group after the other.
struct Grouped<const N: usize>
where
    [u64; N]: ColumnRow<N>,
{
    rows: ColumnCursor<[u64; N], N, Env>,
    /// Where the group is in a row.
    field: usize,
    group: Option<u64>,
}
impl<const N: usize> Grouped<N>
where
    [u64; N]: ColumnRow<N>,
{
    fn new(rows: &ColumnRun<[u64; N], N, Env>, field: usize) -> Self {
        Self {
            rows: rows.cursor(),
            field,
            group: None,
        }
    }
    /// Turn to the next group, after the last row of the one before. The answer is its first
    /// row, which [`Self::next`] returns as well.
    async fn turn(&mut self) -> io::Result<Option<[u64; N]>> {
        let first = self.rows.fill().await?.map(|rows| rows[0]);
        self.group = first.map(|row| row[self.field]);
        Ok(first)
    }
    /// The next row of the group.
    async fn next(&mut self) -> io::Result<Option<[u64; N]>> {
        let row = self.rows.fill().await?.map(|rows| rows[0]);
        let row = row.filter(|row| Some(row[self.field]) == self.group);
        if row.is_some() {
            self.rows.consume(1);
        }
        Ok(row)
    }
}
