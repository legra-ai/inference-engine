//! A closed graph as shapes see it.
use super::{
    Graph, Stated, View,
    key::Order,
    run::{Keys, Run},
};
use std::{io, sync::Arc};

impl Graph {
    /// What the graph has now, without the axioms that the output does not have either. They
    /// say nothing about the data, unless the input states them.
    pub async fn view_of_data(&mut self, stated: &Stated) -> io::Result<View> {
        let (view, _) = self.view().await?;
        let axioms = self.handle.0.axioms();
        if !axioms.are_hidden() {
            return Ok(view);
        }
        let env = self.env().clone();
        let mut runs = Vec::new();
        // No two runs have the same row.
        for run in view.runs() {
            let mut hidden = env.sort();
            for keys in stated.runs.iter() {
                hidden = hidden.without(keys.clone());
            }
            let mut rows = run.keys.cursor();
            while let Some(keys) = rows.next().await? {
                let keys = keys.iter().copied();
                // bounded: one block of rows.
                let keys: Vec<_> = keys
                    .filter(|key| axioms.hides(&key.triple(Order::Pos)))
                    .collect();
                hidden.extend(&keys).await?;
            }
            let hidden: Keys = hidden.finish().await?;
            if hidden.is_empty() {
                runs.push(run);
                continue;
            }
            let mut others = env.sort().without(hidden);
            others.push_run(run.keys.clone());
            runs.push(Run::new(others.finish().await?) as Arc<Run>);
        }
        Ok(view.with_runs(runs))
    }
}
