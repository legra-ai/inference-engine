//! What is wrong with conclusions of rules on drafts.
use super::super::{
    Handle,
    findings::FindingRun,
    key::{Key, KeyRange, Order},
    run::Keys,
};
use std::{io, sync::atomic::Ordering};

impl Handle {
    /// Say whether what is found from now on is about a conclusion of a rule on a draft. It is
    /// only certain at the end that such a conclusion is not a temporary fact.
    pub fn find_in_draft(&self, is_there: bool) {
        self.0.finds_in_draft.store(is_there, Ordering::Relaxed);
    }
    /// Take over what was found about these conclusions, and forget the rest. The drafts of a
    /// graph are finished.
    pub(in super::super) async fn settle_findings(&self, refused: &Keys) -> io::Result<()> {
        let mut findings = self.0.findings.lock().await;
        let Some(found) = findings.of_drafts.take() else {
            return Ok(());
        };
        let found: FindingRun = found.finish().await?;
        let mut rows = found.cursor();
        while let Some(rows) = rows.next().await? {
            for row in rows {
                let Some(statement) = row.finding()?.statement else {
                    continue;
                };
                let key = Key::new(Order::Pos, statement);
                let only = KeyRange {
                    first: key,
                    last: key,
                };
                if refused.range(only).next().await?.is_some() {
                    findings.of_graph.extend(&[*row]).await?;
                }
            }
        }
        Ok(())
    }
}
