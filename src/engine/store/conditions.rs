//! What the store finds for rules before a step: the nodes that conform to a condition, and the
//! triples that a query makes.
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
    /// Fill the relations of a program that are for conditions and queries, with the statements
    /// of now.
    pub async fn evaluate_queries(&mut self, program: &RuleProgram) -> io::Result<()> {
        // bounded: the relations of one finite program, as all lists here.
        let conforming: Vec<_> = program.conforming().collect();
        let constructed: Vec<_> = program.constructed().collect();
        if conforming.is_empty() && constructed.is_empty() {
            return Ok(());
        }
        let env = self.env().clone();
        self.settle().await?;
        let relations = conforming.iter().map(|(relation, _)| *relation);
        // The new rows of a query repeat all that is still true.
        let relations = relations.chain(constructed.iter().map(|(relation, _)| *relation));
        self.forget_rows(relations).await?;
        let shared = self.handle.0.clone();
        let queries = shared.queries.get();
        let mut wanted: Vec<_> = conforming.iter().map(|(_, condition)| *condition).collect();
        wanted.extend(
            queries
                .iter()
                .flat_map(|known| known.conditions(&constructed)),
        );
        let view = self.current();
        let mut keys: KeySession = env.sort();
        let mut nodes = None;
        if !wanted.is_empty() {
            let known = shared.conditions.get();
            let known = known.ok_or_else(|| io::Error::other("the run has no conditions"))?;
            let subclasses = shared.subclasses.get();
            let hierarchy = subclasses.map(|known| known.hierarchy.clone());
            let hierarchy = hierarchy.unwrap_or_default();
            let queried = match known.has_queries() {
                true => Some(Statements::of(self, &view).await?),
                false => None,
            };
            let found = known.conforming(self, &view, &hierarchy, &wanted, queried);
            nodes = Some(Box::pin(found).await?);
        }
        for (relation, condition) in &conforming {
            let Some(nodes) = &nodes else {
                break;
            };
            let mut nodes = nodes.of(*condition);
            while let Some(rows) = nodes.next().await? {
                // bounded: one block of rows.
                let mut added = Vec::with_capacity(rows.len());
                for [_, node] in rows {
                    let node = [Id::from_number(*node)];
                    added.extend(Column::rows(*relation, self.groups, &node)?);
                    self.groups += 1;
                }
                keys.extend(&added).await?;
            }
        }
        if let (Some(known), false) = (queries, constructed.is_empty()) {
            let statements = Statements::of(self, &view).await?;
            let made =
                self.make_triples(known, &constructed, nodes.as_ref(), &statements, &mut keys);
            Box::pin(made).await?;
        }
        let keys = keys.finish().await?;
        let structures = self.structures.get_or_insert_default();
        structures.push(&env, keys).await
    }
}
