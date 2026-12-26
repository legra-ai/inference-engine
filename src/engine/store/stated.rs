//! Which facts of a graph the input states.
use super::{
    Graph,
    key::{Key, KeyRange, Order},
    run::Keys,
};
use crate::engine::id::Id;
use std::{io, sync::Arc};

/// The statements of one graph of the input, from before anything was derived.
#[derive(Clone, Default)]
pub(crate) struct Stated {
    // bounded: some for each power of four of the rows.
    pub(super) runs: Arc<[Keys]>,
}
impl Stated {
    /// Whether the input has this triple, with these names for its terms.
    pub async fn contains(&self, triple: [Id; 3]) -> io::Result<bool> {
        let key = Key::new(Order::Pos, triple);
        let only = KeyRange {
            first: key,
            last: key,
        };
        for run in self.runs.iter() {
            if run.range(only).next().await?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
impl Graph {
    /// The statements that the graph has now. Ask before anything is derived.
    pub fn stated(&self) -> Stated {
        if let Some(draft) = &self.draft {
            // It starts with earlier conclusions.
            return draft.stated.clone();
        }
        Stated {
            runs: self.relation.runs().map(|(_, keys)| keys).collect(),
        }
    }
}
