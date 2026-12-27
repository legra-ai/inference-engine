//! The relations with the nodes that conform to a condition.
use super::{
    graph::Graph, run::KeySession, service::Handle, solutions::Statements, structures::Column,
    validation::KnownConditions,
};
use crate::{engine::id::Id, reasoning::RuleProgram};
use std::io;

impl Handle {
    /// Let rules have these conditions. Nothing was handed out yet.
    pub fn know_conditions(&self, known: KnownConditions) -> io::Result<()> {
        let set = self.0.conditions.set(known);
        set.map_err(|_| io::Error::other("a run has one set of conditions"))
    }
}
impl Graph {
    /// Fill the relations of a program that are for conditions with the nodes of now.
    pub async fn find_conforming(&mut self, program: &RuleProgram) -> io::Result<()> {
        let env = self.env().clone();
        self.settle().await?;
        // bounded: the relations of one finite program, as the other one.
        let (relations, wanted): (Vec<_>, Vec<_>) = program.conforming().unzip();
        self.forget_rows(relations.iter().copied()).await?;
        let shared = self.handle.0.clone();
        let known = shared.conditions.get();
        let known = known.ok_or_else(|| io::Error::other("the run has no conditions"))?;
        let subclasses = shared.subclasses.get();
        let hierarchy = subclasses.map(|known| known.hierarchy.clone());
        let hierarchy = hierarchy.unwrap_or_default();
        let view = self.current();
        let queried = match known.has_queries() {
            true => Some(Statements::of(self, &view).await?),
            false => None,
        };
        let found = known.conforming(self, &view, &hierarchy, &wanted, queried);
        let mut rows = Box::pin(found).await?.cursor();
        let mut keys: KeySession = env.sort();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut added = Vec::with_capacity(rows.len());
            for [condition, node] in rows {
                let is_it = |wanted: &usize| *wanted as u64 == *condition;
                let place = wanted.iter().position(is_it);
                let place = place.ok_or_else(|| io::Error::other("nobody asked for this"))?;
                let node = [Id::from_number(*node)];
                added.extend(Column::rows(relations[place], self.groups, &node)?);
                self.groups += 1;
            }
            keys.extend(&added).await?;
        }
        let keys = keys.finish().await?;
        let structures = self.structures.get_or_insert_default();
        structures.push(&env, keys).await
    }
}
