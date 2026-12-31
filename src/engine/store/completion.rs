//! Writes what was inferred for a graph, once it is complete.
use super::{
    equality::Expansion,
    graph::{Graph, Purpose},
    run::Keys,
};
use std::io;

impl Graph {
    /// Write what was inferred, if that was not done yet: each row stands for the rows
    /// with every combination of the terms that its terms represent.
    pub async fn complete(&mut self) -> io::Result<()> {
        self.settle().await?;
        self.check_names().await?;
        let Some(mut classes) = self.classes.take() else {
            return self.release().await;
        };
        if self.purpose == Purpose::Output {
            self.handle.respell_findings(self.name, &classes).await?;
        }
        if self.purpose != Purpose::Output || !self.handle.0.writes_facts() {
            return Ok(());
        }
        if let Some(names) = classes.take_caused().await? {
            self.count_combined(&classes, &names).await?;
        }
        let view = self.relation.view();
        let expansion = Expansion::new(self.handle.clone(), self.name, &classes).await?;
        expansion.write(&view, &classes).await
    }
    /// Write the rows that were held back.
    async fn release(&mut self) -> io::Result<()> {
        let Some(stated) = self.held_back_from.take() else {
            return Ok(());
        };
        let mut session = self.env().sort();
        for keys in stated.runs.iter() {
            session = session.without(keys.clone());
        }
        for run in self.relation.view().runs() {
            session.push_run(run.keys.clone());
        }
        let inferred: Keys = session.finish().await?;
        let shared = &self.handle.0;
        shared.count_inferred(inferred.rows(), 0)?;
        shared.emit_inferred(&inferred, self.name.name()).await
    }
    /// Write all rows to the output, whatever their origin.
    pub async fn publish(&mut self) -> io::Result<()> {
        for run in self.view().await?.0.runs() {
            let shared = &self.handle.0;
            shared.publish(&run.keys, self.name.name()).await?;
        }
        Ok(())
    }
}
