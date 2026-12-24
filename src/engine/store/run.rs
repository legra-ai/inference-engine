//! Sorted distinct triples that never change.
use super::{
    Env,
    key::{Key, KeyRange, Order},
};
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::OnceCell;

pub(super) type Keys = ColumnRun<Key, 5, Env>;
pub(super) type KeyCursor = ColumnCursor<Key, 5, Env>;
pub(super) type KeySession = ColumnSession<Key, 5, Env>;

/// The order of a copy, and the predicate that it is limited to.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Copied {
    pub order: Order,
    pub predicate: Option<u64>,
}

/// The rows of a graph that were found together, in `Pos` order.
pub(super) struct Run {
    pub keys: Keys,
    /// Copies of the rows in other orders, made on demand.
    // bounded: two orders, and one copy for each predicate that is looked up so.
    copies: Mutex<HashMap<Copied, Arc<OnceCell<Keys>>>>,
}
impl Run {
    pub fn new(keys: Keys) -> Arc<Self> {
        Arc::new(Self {
            keys,
            copies: Mutex::default(),
        })
    }
    /// The rows in another order, or those of one predicate.
    pub async fn ordered(&self, env: &Arc<Env>, wanted: Copied) -> io::Result<Keys> {
        if wanted.order == Order::Pos {
            return Ok(self.keys.clone());
        }
        let cell = {
            let mut copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
            copies.entry(wanted).or_default().clone()
        };
        let copy = cell.get_or_try_init(|| self.copy(env, wanted));
        copy.await.cloned()
    }
    async fn copy(&self, env: &Arc<Env>, wanted: Copied) -> io::Result<Keys> {
        let range = wanted
            .predicate
            .map_or(KeyRange::ALL, |p| KeyRange::prefix(&[p]));
        let count = self.keys.estimate(range);
        let (mut session, _turn): (KeySession, _) = env.sort_in_turn(count).await;
        let mut rows = self.keys.range(range);
        let mut copied = Vec::new();
        while let Some(keys) = rows.next().await? {
            copied.clear();
            copied.extend(
                keys.iter()
                    .map(|key| Key::new(wanted.order, key.triple(Order::Pos))),
            );
            session.extend(&copied).await?;
        }
        Ok(session.finish().await?)
    }
}
