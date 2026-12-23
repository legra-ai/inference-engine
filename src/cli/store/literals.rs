//! Types every literal of a graph by its value, which was looked at while loading.
use super::{
    Env,
    graph::Graph,
    key::{Key, Order},
    lexicon::{Lexicon, MemberRow},
    relation::View,
    run::{KeySession, Keys},
    tasks::Tasks,
};
use crate::cli::{
    datatypes::Mentions,
    id::{Id, TermClass},
};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, ops::Bound, sync::Arc};

/// A set of terms.
type Terms = ColumnSession<[u64; 1], 1, Env>;

/// How literals are typed.
pub(in crate::cli) struct Typing {
    pub rdf_type: Id,
    /// The datatypes of the map, and their IRIs.
    // bounded: one per mapped datatype.
    pub classes: Vec<(RdfMappedDatatype, Id)>,
    /// Whether to pass over literals without a value.
    pub tolerant: bool,
}
/// The literals and triple terms of some rows.
struct Found {
    literals: Terms,
    triples: Terms,
    /// Whether every literal has a value.
    certain: bool,
}
impl Found {
    fn new(env: &Arc<Env>) -> Self {
        Self {
            literals: env.sort_few(),
            triples: env.sort_few(),
            certain: true,
        }
    }
    fn fork(&self) -> Self {
        Self {
            literals: self.literals.fork().with_workers(1),
            triples: self.triples.fork().with_workers(1),
            certain: true,
        }
    }
    async fn add(&mut self, id: Id, map: RdfMappedDatatypeSet) -> io::Result<()> {
        let class = id.class();
        if class == TermClass::Triple {
            self.triples.extend(&[[id.number()]]).await?;
        } else if class.datatype().is_some_and(|d| map.contains(d)) {
            self.certain &= !matches!(class, TermClass::UncertainLiteral(_));
            self.literals.extend(&[[id.number()]]).await?;
        }
        Ok(())
    }
    async fn flush(mut self) -> io::Result<Self> {
        self.literals.flush().await?;
        self.triples.flush().await?;
        Ok(self)
    }
    async fn join(&mut self, other: Self) -> io::Result<()> {
        self.literals.join(other.literals).await?;
        self.triples.join(other.triples).await?;
        self.certain &= other.certain;
        Ok(())
    }
    /// The objects of some rows. In this order, equal ones are mostly neighbours.
    async fn read(
        mut self,
        keys: Keys,
        part: (Bound<Key>, Bound<Key>),
        map: RdfMappedDatatypeSet,
    ) -> io::Result<Self> {
        let mut rows = keys.range(part);
        let mut last = None;
        while let Some(keys) = rows.next().await? {
            for key in keys {
                let object = key.fields()[1];
                if last.replace(object) != Some(object) {
                    self.add(Id::from_number(object), map).await?;
                }
            }
        }
        self.flush().await
    }
    /// Add the literals in the triple terms, which can have further ones.
    async fn descend(
        &mut self,
        lexicon: &Lexicon,
        env: &Arc<Env>,
        map: RdfMappedDatatypeSet,
    ) -> io::Result<()> {
        loop {
            let triples = std::mem::replace(&mut self.triples, env.sort_few());
            let triples = triples.finish().await?;
            if triples.is_empty() {
                return Ok(());
            }
            let mut rows = triples.cursor();
            while let Some(rows) = rows.next().await? {
                for [triple] in rows {
                    let [_, _, object] = lexicon.components(Id::from_number(*triple)).await?;
                    self.add(object, map).await?;
                }
            }
        }
    }
}

impl Typing {
    fn map(&self) -> RdfMappedDatatypeSet {
        self.classes.iter().map(|(datatype, _)| *datatype).collect()
    }
    /// The bit of each datatype in a [`MemberRow`], and its IRI.
    pub fn bits(&self) -> Vec<(u64, Id)> {
        // bounded: one per mapped datatype.
        let bits = |datatype| Mentions([datatype].into_iter().collect()).to_bits();
        let classes = self.classes.iter();
        classes
            .map(|(datatype, class)| (bits(*datatype), *class))
            .collect()
    }
    /// The typings of some literals.
    async fn apply(
        self: Arc<Self>,
        literals: ColumnRun<[u64; 1], 1, Env>,
        part: (Bound<[u64; 1]>, Bound<[u64; 1]>),
        members: ColumnRun<MemberRow, 2, Env>,
        mut typings: KeySession,
    ) -> io::Result<KeySession> {
        let classes = self.bits();
        let mut members = members.cursor();
        let mut literals = literals.range(part);
        while let Some(rows) = literals.next().await? {
            for [literal] in rows {
                let Some(known) = members.seek(&[*literal, 0]).await? else {
                    break;
                };
                let [id, datatypes] = known[0];
                if id != *literal {
                    continue;
                }
                let classes = classes.iter().filter(|(bit, _)| datatypes & bit != 0);
                // bounded: one per mapped datatype.
                let rows: Vec<_> = classes
                    .map(|(_, class)| {
                        Key::new(Order::Pos, [Id::from_number(id), self.rdf_type, *class])
                    })
                    .collect();
                typings.extend(&rows).await?;
            }
        }
        typings.flush().await?;
        Ok(typings)
    }
}

impl Graph {
    /// Type the literals of a view. `None` if one of them has no value and `typing`
    /// does not tolerate that. Returns the number of new typings.
    pub async fn type_literals(&mut self, view: &View, typing: Typing) -> io::Result<Option<u64>> {
        /// Rows that are worth a task.
        const PART: u64 = 256 * 1024;
        let shared = self.handle.0.clone();
        let (env, lexicon) = (&shared.env, &shared.lexicon);
        let (workers, map) = (env.budget.workers(), typing.map());
        let mut found = Found::new(env);
        let empty = found.fork();
        let parts = view.runs().into_iter().flat_map(|run| {
            let parts = run.keys.split(.., PART).into_iter();
            parts.map(move |part| (run.keys.clone(), part))
        });
        let read = |(keys, part)| empty.fork().read(keys, part, map);
        let mut tasks = Tasks::new(workers, parts, read);
        while let Some(part) = tasks.next().await? {
            found.join(part).await?;
        }
        found.descend(lexicon, env, map).await?;
        if !found.certain && !typing.tolerant {
            return Ok(None);
        }
        let literals = found.literals.finish().await?;
        let Some(members) = lexicon.members().await? else {
            return Ok(Some(0));
        };
        let sort = ColumnSession::with_storage(env.budget.plan(), env.clone()).distinct();
        let mut typings = self.relation.others(sort);
        let empty = typings.fork();
        let typing = Arc::new(typing);
        let apply = |part| {
            let (literals, members) = (literals.clone(), members.clone());
            typing.clone().apply(literals, part, members, empty.fork())
        };
        let mut tasks = Tasks::new(workers, literals.split(.., PART).into_iter(), apply);
        while let Some(part) = tasks.next().await? {
            typings.join(part).await?;
        }
        drop(tasks);
        if let Some(spelled) = shared.spelled.get() {
            let shared = spelled.typings(env, lexicon, view, &typing).await?;
            typings.push_run(shared);
        }
        let typings = typings.with_workers(workers).finish().await?;
        self.settle().await?;
        self.infer(typings).await.map(Some)
    }
}
