//! Finds conclusions that say that a node expression has failed.
use super::super::{
    Handle,
    graph::Graph,
    key::{KeyRange, Order},
    run::Keys,
};
use crate::engine::id::{GraphId, Id};
use std::{io, sync::PoisonError};

/// The terms by which the store recognizes the checks of a program.
pub(crate) struct KnownChecks {
    /// The predicate of every such conclusion.
    pub predicate: Id,
    /// The subject for each check, in the order of the program.
    // bounded: the rules of one finite program.
    pub subjects: Vec<Id>,
}
/// A check that has found something.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Failed {
    /// Its number in the program.
    pub check: usize,
    /// The focus node. `None` for a rule without one.
    pub focus: Option<Id>,
    pub graph: GraphId,
}
impl Handle {
    /// Let the run fail when one of these checks finds something. Nothing was handed out yet.
    pub fn know_checks(&self, known: KnownChecks) -> io::Result<()> {
        let set = self.0.checks.set(known);
        set.map_err(|_| io::Error::other("a run has one set of checks"))
    }
    /// What made the last evaluation fail, if it was a check.
    pub fn take_failed(&self) -> Option<Failed> {
        let failed = self.0.failed.lock();
        failed.unwrap_or_else(PoisonError::into_inner).take()
    }
}
impl Graph {
    /// End the run if one of these new conclusions is that of a check.
    pub(in super::super) async fn refuse_failures(&self, keys: &Keys) -> io::Result<()> {
        let shared = &self.handle.0;
        let Some(checks) = shared.checks.get() else {
            return Ok(());
        };
        let mut rows = keys.range(KeyRange::prefix(&[checks.predicate.number()]));
        while let Some(keys) = rows.next().await? {
            for key in keys {
                let [subject, _, focus] = key.triple(Order::Pos);
                let mut subjects = checks.subjects.iter();
                let Some(check) = subjects.position(|known| *known == subject) else {
                    continue;
                };
                let failed = Failed {
                    check,
                    focus: (focus != subject).then_some(focus),
                    graph: self.name,
                };
                let kept = shared.failed.lock();
                *kept.unwrap_or_else(PoisonError::into_inner) = Some(failed);
                return Err(io::Error::other("a node expression of a SHACL rule failed"));
            }
        }
        Ok(())
    }
}
