//! Takes the graphs of the input out of what was loaded, one by one.
use super::{
    Handle,
    graph::{Graph, Purpose},
    key::Key,
    lexicon::Lexicon,
    relation::Relation,
};
use crate::engine::{
    datatypes::Mentions,
    id::{GraphId, Id, TermClass},
};
use std::{collections::HashMap, io};

/// What the rows of a named graph mention.
#[derive(Default)]
struct Taken {
    mentions: Mentions,
    /// The terms of the last row, which are often those of the next one.
    last: [u64; 3],
}
impl Taken {
    async fn look(
        &mut self,
        lexicon: &Lexicon,
        datatypes: &HashMap<Id, Mentions>,
        row: [u64; 3],
    ) -> io::Result<()> {
        let last = std::mem::replace(&mut self.last, row);
        for (number, _) in row.iter().zip(last).filter(|(new, old)| *new != old) {
            let id = Id::from_number(*number);
            let mentions = match id.class() {
                TermClass::Triple => lexicon.mentions(id).await?,
                TermClass::Iri => datatypes.get(&id).copied().unwrap_or_default(),
                class => match class.datatype() {
                    Some(datatype) => Mentions([datatype].into_iter().collect()),
                    None => continue,
                },
            };
            self.mentions = self.mentions.with(mentions);
        }
        Ok(())
    }
}

impl Handle {
    /// The next graph with statements of the input. It is handed out once.
    pub async fn next_graph(&self, after: Option<GraphId>) -> io::Result<Option<Graph>> {
        let env = &self.0.env;
        let mut loaded = self.0.loaded.lock().await;
        let mentions = loaded.default_mentions;
        if after.is_none() && !loaded.default.is_empty() {
            let relation = std::mem::take(&mut loaded.default);
            let graph = self.graph(GraphId::DEFAULT, mentions, relation, Purpose::Output);
            return Ok(Some(graph));
        }
        let Some(quads) = loaded.quads.single(env).await?.cloned() else {
            return Ok(None);
        };
        let last = after.and_then(GraphId::name).map_or(0, Id::number);
        let mut rows = quads.range([last + 1, 0, 0, 0]..);
        let Some([name, ..]) = rows.fill().await?.map(|rows| rows[0]) else {
            return Ok(None);
        };
        let datatypes = &loaded.datatypes;
        let mut taken = Taken::default();
        let mut session = env.sort();
        rows.restart([name, 0, 0, 0]..[name + 1, 0, 0, 0]);
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut keys = Vec::with_capacity(rows.len());
            for [_, p, o, s] in rows {
                taken.look(&self.0.lexicon, datatypes, [*p, *o, *s]).await?;
                keys.push(Key::pack([*p, *o, *s]));
            }
            session.extend(&keys).await?;
        }
        let mut relation = Relation::default();
        relation.push(env, session.finish().await?).await?;
        let name = GraphId::named(Id::from_number(name));
        Ok(Some(self.graph(
            name,
            taken.mentions,
            relation,
            Purpose::Output,
        )))
    }
    /// Whether the input has no statement.
    pub async fn is_empty(&self) -> bool {
        let loaded = self.0.loaded.lock().await;
        loaded.default.is_empty() && loaded.quads.runs().is_empty()
    }
}
