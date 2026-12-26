//! What should have been a list, and was not used.
use super::Graph;
use crate::{
    engine::{Short, finding::Finding, id::Id},
    reasoning::{MalformedList, ReasoningError},
};
use std::io;

/// Reading a list fails as any other reading does.
impl From<ReasoningError<Self>> for io::Error {
    fn from(error: ReasoningError<Self>) -> Self {
        match error {
            ReasoningError::Storage(error) => error,
            error => Self::other(error),
        }
    }
}

impl Graph {
    /// Report a list that the rules cannot use. An error in a strict run.
    pub async fn leave_out_list(
        &self,
        statement: [Id; 3],
        reason: MalformedList,
    ) -> io::Result<()> {
        if self.is_draft() {
            // The graph that has the result tells about it, if it is still there.
            return Ok(());
        }
        let handle = &self.handle;
        if !handle.0.strict {
            let finding = Finding::of_list(self.name, statement, reason);
            return handle.report(&finding).await;
        }
        let [subject, property, _] = statement;
        let property = handle.text(property).await?;
        let subject = handle.text(subject).await?;
        let place = format!("{} of {}", Short(&property), Short(&subject));
        Err(io::Error::other(format!(
            "malformed list: {place}: {reason}"
        )))
    }
}
