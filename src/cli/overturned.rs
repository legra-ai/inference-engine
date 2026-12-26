//! The message for a `NOT` that a later fact made false, or a `GROUP` that it changed.
use super::{id::GraphId, rule_files::RuleFiles, store::Handle};
use crate::{
    engine::{RuleNames, Words},
    reasoning::OverturnedPart,
};
use std::io;

/// A run that ended with an error, and what is known about it.
pub(super) struct EndedRun<'a> {
    /// The rules of a shapes graph.
    pub names: RuleNames,
    pub storage: &'a Handle,
    pub files: Option<&'a RuleFiles>,
    pub graph: GraphId,
}
impl EndedRun<'_> {
    /// The error with the rule, the facts and what to do, if a `NOT` or `GROUP` caused it.
    pub async fn explain(&self, error: anyhow::Error) -> anyhow::Error {
        match self.overturned().await {
            Ok(Some(message)) => anyhow::Error::msg(message),
            Ok(None) => error,
            // Without its facts the first error still says what happened.
            Err(reading) => error.context(reading),
        }
    }
    async fn overturned(&self) -> io::Result<Option<String>> {
        let Some(negation) = self.storage.overturned() else {
            return Ok(None);
        };
        let (rule, alone) = match (self.files, self.names.get(negation.rule)) {
            (Some(files), _) => (
                files.place(negation.rule),
                "the rule file alone on that file",
            ),
            (None, Some(rule)) => (
                rule.to_string(),
                "the SHACL rules on that file with --rules none",
            ),
            (None, None) => return Ok(None),
        };
        let words = Words(self.storage.clone());
        // bounded: the patterns of one `NOT` or `GROUP`.
        let mut facts = String::new();
        for fact in negation.facts.iter() {
            facts.push_str("\n ");
            for term in fact {
                facts.push(' ');
                facts.push_str(&words.term(*term).await?);
            }
        }
        let graph = words.graph(self.graph).await?;
        let (part, happened) = match negation.part {
            OverturnedPart::Not => (
                "NOT",
                format!(
                    "used a NOT that is no longer true. When the rule ran, nothing matched the \
                     NOT. Later the other rules of --rules led to this:{facts}"
                ),
            ),
            OverturnedPart::Group => (
                "GROUP",
                format!(
                    "used a GROUP that has other solutions now. The other rules of --rules \
                     went on after the rule ran.{}{facts}",
                    match facts.is_empty() {
                        true => "",
                        false => " These facts belong to a group that changed:",
                    }
                ),
            ),
        };
        Ok(Some(format!(
            "in {graph}, {rule} {happened}\nSo a conclusion of the rule can be wrong, and the \
             run stopped. There are two ways to solve this. Run the other rules first, write \
             their result to a file, and run {alone}. Or change the \
             {part}, so that it asks for facts that only your own rules or the input have."
        )))
    }
}
