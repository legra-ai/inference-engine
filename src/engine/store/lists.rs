//! What should have been a list, and was not used.
use super::Handle;
use crate::{
    engine::{
        Short,
        finding::Finding,
        id::{GraphId, Id},
    },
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

impl Handle {
    /// Report a list that the rules cannot use. An error in a strict run.
    pub async fn leave_out_list(
        &self,
        graph: GraphId,
        statement: [Id; 3],
        reason: MalformedList,
    ) -> io::Result<()> {
        if !self.0.strict {
            let finding = Finding::of_list(graph, statement, reason);
            return self.report(&finding).await;
        }
        let [subject, property, _] = statement;
        let property = self.text(property).await?;
        let subject = self.text(subject).await?;
        let place = format!("{} of {}", Short(&property), Short(&subject));
        Err(io::Error::other(format!(
            "malformed list: {place}: {reason}"
        )))
    }
}
