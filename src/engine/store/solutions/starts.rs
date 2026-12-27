use super::{super::Env, bag::Bag, rows::RowSession, slot::Slot};
use crate::engine::id::Id;
use std::{io, sync::Arc};

/// Collects what a query starts with: values for some variables, once for each time that the
/// query has to run.
pub(crate) struct Starts {
    session: RowSession,
    columns: usize,
    next: u64,
}
impl Starts {
    /// As many values each as the query has columns.
    pub(in crate::engine::store) fn new(env: &Arc<Env>, columns: usize) -> Self {
        Self {
            session: RowSession::new(env, columns + 1),
            columns,
            next: 0,
        }
    }
    /// Add a start. The first one has the place 0. Equal ones are allowed.
    pub async fn push(&mut self, values: &[Id]) -> io::Result<()> {
        assert_eq!(values.len(), self.columns, "one value for each column");
        let values = values.iter().map(|value| value.number());
        self.session.push([self.next].into_iter().chain(values));
        self.next += 1;
        self.session.settle().await
    }
    pub(super) async fn finish(self, columns: &[Slot]) -> io::Result<Bag> {
        let mut all = vec![Slot::Start];
        all.extend(columns);
        Bag::finish(self.session, all).await
    }
}
