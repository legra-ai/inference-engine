use super::{budget::Budget, disk::Disk};
use std::sync::Arc;

/// The resources that every part of the store shares.
pub(in crate::cli) struct Env {
    pub budget: Budget,
    pub disk: Arc<Disk>,
}
