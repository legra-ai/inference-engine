//! The message for a `NOT` that a later fact made false.
use super::{id::GraphId, printer::Printer, rule_files::RuleFiles, store::Handle};
use std::io;

/// A run that ended with an error, and what is known about it.
pub(super) struct EndedRun<'a> {
    pub storage: &'a Handle,
    pub files: Option<&'a RuleFiles>,
    pub graph: GraphId,
}
impl EndedRun<'_> {
    /// The error with the rule, the facts and what to do, if a `NOT` caused it.
    pub async fn explain(&self, error: anyhow::Error) -> anyhow::Error {
        match self.overturned().await {
            Ok(Some(message)) => anyhow::Error::msg(message),
            Ok(None) => error,
            // Without its facts the first error still says what happened.
            Err(reading) => error.context(reading),
        }
    }
    async fn overturned(&self) -> io::Result<Option<String>> {
        let (Some(negation), Some(files)) = (self.storage.overturned(), self.files) else {
            return Ok(None);
        };
        let printer = Printer::new(self.storage.clone(), self.graph);
        // bounded: the patterns of one `NOT`.
        let mut facts = String::new();
        for fact in negation.facts.iter() {
            facts.push_str("\n ");
            for term in fact {
                facts.push(' ');
                facts.push_str(&printer.text(*term).await?);
            }
        }
        let rule = files.place(negation.rule);
        let graph = printer.graph(self.graph).await?;
        Ok(Some(format!(
            "in {graph}, {rule} used a NOT that is no longer true. When the rule ran, nothing \
             matched the NOT. Later the other rules of --rules led to this:{facts}\nSo a \
             conclusion of the rule can be wrong, and the run stopped. There are two ways to \
             solve this. Run the other rules first, write their result to a file, and run the \
             rule file alone on that file. Or change the NOT, so that it asks for facts that \
             only your own rules or the input have."
        )))
    }
}
