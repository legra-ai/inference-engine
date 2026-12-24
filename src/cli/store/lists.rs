//! What should have been a list, and was not used.
use super::Handle;
use crate::{
    cli::{id::Id, printer::Printer},
    reasoning::{MalformedList, ReasoningError},
};
use std::{collections::BTreeSet, fmt, io};

/// Facts that say that something has a list, where what it has is none.
///
/// It is no contradiction, and the kinds of data quality findings have none for it, so
/// people get a notice. A strict run ends instead.
#[derive(Clone, Default)]
pub(in crate::cli) struct UnusedLists {
    strict: bool,
    count: u64,
    /// The first ones in the order of their texts, so that the workers do not matter.
    // bounded: `UnusedLists::LISTED` lines and one.
    first: BTreeSet<String>,
}
impl UnusedLists {
    const LISTED: usize = 3;

    pub fn new(strict: bool) -> Self {
        Self {
            strict,
            ..Self::default()
        }
    }
}
impl fmt::Display for UnusedLists {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.count == 0 {
            return Ok(());
        }
        match self.count {
            1 => writeln!(f, "1 OWL list is malformed and was not used")?,
            many => writeln!(f, "{many} OWL lists are malformed and were not used")?,
        }
        for line in &self.first {
            writeln!(f, "  {line}")?;
        }
        let others = self.count - self.first.len() as u64;
        if others > 0 {
            writeln!(f, "  and {others} more")?;
        }
        Ok(())
    }
}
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
    /// Remember a list that the rules cannot use. An error in a strict run.
    pub async fn leave_out_list(
        &self,
        [subject, property, _]: [Id; 3],
        reason: MalformedList,
    ) -> io::Result<()> {
        let property = self.text(property).await?;
        let subject = self.text(subject).await?;
        let line = format!(
            "{} of {}: {reason}",
            Printer::shortened(&property),
            Printer::shortened(&subject)
        );
        let mut lists = self.0.unused_lists.lock().await;
        if lists.strict {
            return Err(io::Error::other(format!("malformed list: {line}")));
        }
        lists.count += 1;
        lists.first.insert(line);
        if lists.first.len() > UnusedLists::LISTED {
            lists.first.pop_last();
        }
        Ok(())
    }
    /// The notice about lists that were not used.
    pub async fn unused_lists(&self) -> UnusedLists {
        self.0.unused_lists.lock().await.clone()
    }
}
