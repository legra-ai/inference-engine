//! Facts with other names of their terms, and their proofs.
use super::{
    RepresentativeStore,
    links::{Failure, Links},
};
use rdf_reasoning::RuleId;

/// The rules that give each position of a fact another name.
const REPLACING: [RuleId; 3] = [RuleId::EqRepS, RuleId::EqRepP, RuleId::EqRepO];

impl<S: RepresentativeStore> Links<'_, S> {
    /// State a fact with other names, given it and the facts that each old name is
    /// equal to the new one.
    pub async fn rename(
        &mut self,
        mut row: [S::Term; 3],
        names: [S::Term; 3],
    ) -> Result<(), Failure<S>> {
        for (position, name) in names.into_iter().enumerate() {
            if row[position] == name {
                continue;
            }
            let equal = self.equal(&row[position], &name);
            let mut renamed = row.clone();
            renamed[position] = name;
            let premises = vec![equal, row];
            self.conclude(REPLACING[position], premises, renamed.clone())
                .await?;
            row = renamed;
        }
        Ok(())
    }
    /// State a fact about any members of classes, if it follows from the one about
    /// their representatives. The answer is whether it does.
    pub async fn state(&mut self, fact: &[S::Term; 3]) -> Result<bool, Failure<S>> {
        let mut row = fact.clone();
        for term in &mut row {
            *term = self.representative(term).await?;
        }
        let known = self.store.contains(&row).await;
        if !known.map_err(crate::reasoning::ReasoningError::Storage)? {
            return Ok(false);
        }
        for (term, name) in fact.iter().zip(&row) {
            if term != name {
                self.turn(term, name).await?;
            }
        }
        self.rename(row, fact.clone()).await?;
        Ok(true)
    }
}
