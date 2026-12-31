//! The relations that have a class and all classes below it.
use super::{
    Env,
    graph::Graph,
    key::KeyRange,
    relation::View,
    run::KeySession,
    service::Handle,
    structures::Column,
    tiers::Tiers,
    validation::{Hierarchy, Sets},
};
use crate::{
    engine::id::Id,
    reasoning::{RelationsOrigin, RuleProgram},
};
use sort_governor::{ColumnRun, ColumnSession};
use std::io;
#[cfg(test)]
use std::sync::atomic::Ordering;

/// The place of a relation, and a class in it.
type ClassRow = [u64; 2];
type Classes = ColumnRun<ClassRow, 2, Env>;
type ClassSession = ColumnSession<ClassRow, 2, Env>;

/// Classes below others that count in every graph, beside what the graph itself has.
#[derive(Default)]
pub(crate) struct KnownSubclasses {
    /// The statements of graphs of the input.
    pub hierarchy: Hierarchy,
    /// Each class with one above it.
    // bounded: by the statements of a shapes graph.
    pub stated: Vec<[Id; 2]>,
}
/// What the relations of one graph have.
#[derive(Default)]
pub(super) struct Subclasses {
    known: Tiers<ClassRow, 2>,
    /// The rows when somebody looked last.
    seen: Option<View>,
    /// Whose relations have all classes that `seen` gives them.
    complete: Option<RelationsOrigin>,
}

impl Handle {
    /// Let these subclasses count in every graph. Nothing was handed out yet.
    pub fn know_subclasses(&self, known: KnownSubclasses) -> io::Result<()> {
        let set = self.0.subclasses.set(known);
        set.map_err(|_| io::Error::other("a run has one hierarchy of classes"))
    }
}
impl Graph {
    /// Add the classes that are new in the relations with subclasses which a program reads.
    /// Returns whether there are some.
    pub async fn find_subclasses(&mut self, program: &RuleProgram) -> io::Result<bool> {
        const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
        // The rules of a profile run between the steps of a rule set, and have no such relation.
        if program.subclasses().next().is_none() {
            return Ok(false);
        }
        let env = self.env().clone();
        self.settle().await?;
        let below = self.handle.resolve_iri(SUBCLASS).await?;
        let below = self.representative(below).await?;
        let view = self.current();
        let origin = program.relations_origin();
        if self.is_complete(&origin, &view, below).await? {
            self.subclasses.seen = Some(view);
            return Ok(false);
        }
        #[cfg(test)]
        env.class_lookups
            .fetch_add(program.subclasses().count(), Ordering::Relaxed);
        let mut first: ClassSession = env.sort_few();
        for (place, class) in program.subclasses() {
            let class = self.handle.resolve_iri(class).await?;
            let class = self.representative(class).await?;
            first.extend(&[[place as u64, class.number()]]).await?;
        }
        let first = first.finish().await?;
        if self.has_all(&first, &view, below).await? {
            self.subclasses.seen = Some(view);
            self.subclasses.complete = Some(origin);
            return Ok(false);
        }
        let shared = self.handle.0.clone();
        let mut runs = view.runs();
        let mut stated = Vec::new();
        if let Some(known) = shared.subclasses.get() {
            runs.extend(known.hierarchy.runs().iter().cloned());
            for [class, above] in &known.stated {
                let class = self.representative(*class).await?;
                stated.push([class, self.representative(*above).await?]);
            }
        }
        // Equality can have changed the order.
        stated.sort_unstable_by_key(|[_, above]| above.number());
        let sets = Sets {
            env: &env,
            below: below.number(),
            stated: &stated,
        };
        let found = sets.with_subclasses(&runs, first).await?;
        let mut new: ClassSession = env.sort_few();
        for run in self.subclasses.known.runs() {
            new = new.without(run.clone());
        }
        for run in found.runs() {
            new.push_run(run.clone());
        }
        let new = new.finish().await?;
        self.subclasses.seen = Some(view);
        self.subclasses.complete = Some(origin);
        if new.is_empty() {
            return Ok(false);
        }
        self.subclasses.known.push(&env, new.clone()).await?;
        let mut keys: KeySession = env.sort();
        let mut rows = new.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut added = Vec::with_capacity(rows.len());
            for [place, class] in rows {
                let place = usize::try_from(*place).map_err(io::Error::other)?;
                let class = [Id::from_number(*class)];
                added.extend(Column::rows(place, self.groups, &class)?);
                self.groups += 1;
            }
            keys.extend(&added).await?;
        }
        let keys = keys.finish().await?;
        let structures = self.structures.get_or_insert_default();
        structures.push(&env, keys).await?;
        Ok(true)
    }
    /// Whether the relations of these rules have everything, without a look at each class. Once
    /// terms are equal, a class can also be the one above a class of the shapes graph, of which
    /// the graph has no statement.
    async fn is_complete(
        &self,
        origin: &RelationsOrigin,
        view: &View,
        below: Id,
    ) -> io::Result<bool> {
        let is_known = self.subclasses.complete.as_ref() == Some(origin);
        let has_renames = self.classes().is_some_and(|all| all.renames().is_some());
        let Some(seen) = self
            .subclasses
            .seen
            .as_ref()
            .filter(|_| is_known && !has_renames)
        else {
            return Ok(false);
        };
        Self::has_none_since(seen, view, below).await
    }
    /// Whether no statement about a subclass was added.
    async fn has_none_since(seen: &View, view: &View, below: Id) -> io::Result<bool> {
        let range = KeyRange::prefix(&[below.number()]);
        for run in view.added(seen) {
            if run.keys.range(range).fill().await?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// Whether the relations have these classes, and no subclass was added since.
    async fn has_all(&self, first: &Classes, view: &View, below: Id) -> io::Result<bool> {
        let Some(seen) = &self.subclasses.seen else {
            return Ok(false);
        };
        let mut missing: ClassSession = self.env().sort_few();
        for run in self.subclasses.known.runs() {
            missing = missing.without(run.clone());
        }
        missing.push_run(first.clone());
        if !missing.finish().await?.is_empty() {
            return Ok(false);
        }
        Self::has_none_since(seen, view, below).await
    }
}
