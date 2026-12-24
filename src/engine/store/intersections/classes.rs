//! The classes that lists name, and how many members they have.
use super::super::{
    key::{Key, KeyRange},
    run::Run,
};
use crate::{engine::id::Id, reasoning::KeptList};
use std::{io, sync::Arc};

pub(super) struct Classes {
    rdf_type: u64,
    /// Sorted.
    // bounded: the members of the lists that are kept.
    ids: Vec<u64>,
}
impl Classes {
    /// Rows that are counted one by one. The estimate for more is good enough.
    const COUNTED: u64 = 4 * 4096;

    pub fn of(rdf_type: Id, lists: &[KeptList<'_, Id>]) -> Self {
        let members = lists.iter().flat_map(|list| list.members);
        let mut ids: Vec<_> = members.map(|class| class.number()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.shrink_to_fit();
        Self {
            rdf_type: rdf_type.number(),
            ids,
        }
    }
    pub const fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn place(&self, class: Id) -> u32 {
        let place = self.ids.binary_search(&class.number());
        // There are far fewer than `u32::MAX` members in all lists.
        place.unwrap_or_else(|_| unreachable!("the members of all lists are here")) as u32
    }
    /// The row that says that a thing is in a class.
    pub fn key(&self, class: u32, thing: u64) -> Key {
        Key::pack([self.rdf_type, self.ids[class as usize], thing])
    }
    pub fn range(&self, class: u32) -> KeyRange {
        KeyRange::prefix(&[self.rdf_type, self.ids[class as usize]])
    }
    /// About how many members each of the `wanted` classes has in some runs: zero only if
    /// there is none. For the others it is zero.
    pub async fn count(
        &self,
        runs: &[Arc<Run>],
        wanted: impl Fn(usize) -> bool + Send,
    ) -> io::Result<Vec<u64>> {
        let mut counts = vec![0; self.ids.len()];
        for run in runs {
            let mut rows = run.keys.range(KeyRange::prefix(&[self.rdf_type]));
            for (class, count) in counts.iter_mut().enumerate().filter(|(c, _)| wanted(*c)) {
                let range = self.range(class as u32);
                let estimate = run.keys.estimate(range);
                if estimate == 0 || estimate > Self::COUNTED {
                    *count += estimate;
                    continue;
                }
                let mut some = rows.seek(&range.first).await?;
                while let Some(keys) = some {
                    let (all, mine) = (keys.len(), keys.partition_point(|k| *k <= range.last));
                    *count += mine as u64;
                    rows.consume(mine);
                    if mine < all {
                        break;
                    }
                    some = rows.fill().await?;
                }
            }
        }
        Ok(counts)
    }
}
