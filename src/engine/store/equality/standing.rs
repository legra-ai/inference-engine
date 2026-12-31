//! Which term of a graph a calculated one is.
//!
//! A rule can calculate `5` in a graph that has `05`. With equality these are one term, and
//! already for the match that calculates it: a later pattern has to find the rows with `05`,
//! and a `NOT` must not miss them. So a calculated literal is looked up by its value among
//! the literals of the graph before anything reads it. Shapes that see what is inferred name
//! literals too, which are looked up in the same way.
use super::{
    super::{
        Env, derive::Bounds, graph::Graph, relation::View, run::Keys, service::Handle, tasks::Tasks,
    },
    Asked, Classes, Pairs, Spelled,
    renames::Lookup,
    values::Values,
};
use crate::engine::id::{Id, TermClass};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};
use sort_governor::{ColumnRun, ColumnSession};
use std::{collections::HashMap, io, sync::Arc};

/// Literals, sorted.
type Terms = ColumnRun<[u64; 1], 1, Env>;

/// The literals that a graph has, or had before others became their representatives.
#[derive(Clone)]
pub(super) struct GraphLiterals {
    terms: Terms,
    /// Up to where the rows of the graph were read.
    read: View,
}
impl GraphLiterals {
    /// Those of a view, of which `known` are some.
    async fn of(
        env: &Arc<Env>,
        view: &View,
        known: Option<Self>,
        datatypes: RdfMappedDatatypeSet,
    ) -> io::Result<Self> {
        /// Rows that one task reads.
        const PART: u64 = 256 * 1024;
        let sort = ColumnSession::with_storage(env.budget.plan(), env.clone());
        let mut found: ColumnSession<[u64; 1], 1, Env> = sort.distinct();
        if let Some(known) = &known {
            found = found.without(known.terms.clone());
        }
        let runs = match &known {
            Some(known) => view.added(&known.read),
            // What a triple term consists of never changes, except for its names.
            None => {
                let structures = view.structures().into_iter().flat_map(View::runs);
                view.runs().into_iter().chain(structures).collect()
            }
        };
        let empty = found.fork();
        let parts = runs.iter().flat_map(|run| {
            let parts = run.keys.split(.., PART).into_iter();
            parts.map(|part| (run.keys.clone(), part))
        });
        let mut tasks = Tasks::new(env.budget.workers(), parts, |(keys, part)| {
            Self::read(keys, part, datatypes, empty.fork())
        });
        while let Some(part) = tasks.next().await? {
            found.join(part).await?;
        }
        drop(tasks);
        let new = found.with_workers(env.budget.workers()).finish().await?;
        let terms = match known {
            Some(known) if new.is_empty() => known.terms,
            Some(known) => {
                let mut all = env.sort();
                all.push_run(known.terms);
                all.push_run(new);
                all.finish().await?
            }
            None => new,
        };
        Ok(Self {
            terms,
            read: view.clone(),
        })
    }
    async fn read(
        keys: Keys,
        part: Bounds,
        datatypes: RdfMappedDatatypeSet,
        mut found: ColumnSession<[u64; 1], 1, Env>,
    ) -> io::Result<ColumnSession<[u64; 1], 1, Env>> {
        let mut rows = keys.range(part);
        while let Some(keys) = rows.next().await? {
            // bounded: one block of rows.
            let mut terms: Vec<_> = keys.iter().map(|key| [key.fields()[1]]).collect();
            terms.dedup();
            terms.retain(|[term]| match Id::from_number(*term).class() {
                TermClass::Literal(Some(datatype)) => datatypes.contains(datatype),
                _ => false,
            });
            found.extend(&terms).await?;
        }
        found.flush().await?;
        Ok(found)
    }
}

/// Finds the terms of a graph for calculated ones.
#[derive(Clone)]
pub(in crate::engine::store) struct Standing {
    handle: Handle,
    /// The literals of the run by their values, and those of the graph. Nothing without
    /// equality.
    literals: Option<(Arc<Spelled>, GraphLiterals)>,
    renames: Option<Pairs>,
    asked: Arc<Asked>,
}
impl Graph {
    /// What finds the terms for calculated ones in a view of this graph.
    pub(in crate::engine::store) async fn standing(&mut self, view: &View) -> io::Result<Standing> {
        let handle = self.handle.clone();
        let mut standing = Standing {
            literals: None,
            renames: self.classes().and_then(Classes::renames).cloned(),
            asked: self
                .classes()
                .map(Classes::asked)
                .cloned()
                .unwrap_or_default(),
            handle,
        };
        if self.classes().is_some()
            && let Some(spelled) = standing.handle.refresh_values().await?
        {
            let env = self.env().clone();
            let known = self
                .classes_mut()
                .and_then(|classes| classes.literals.take());
            let literals = GraphLiterals::of(&env, view, known, spelled.datatypes).await?;
            if let Some(classes) = self.classes_mut() {
                classes.literals = Some(literals.clone());
            }
            standing.literals = Some((spelled, literals));
        }
        Ok(standing)
    }
}
impl Standing {
    /// Replace terms by what the graph has for them: a literal by one with the same value, and
    /// every term by its representative.
    pub async fn replace(&self, terms: &mut [Id]) -> io::Result<()> {
        self.replaced(terms, false).await
    }
    /// The same for terms that a rule has calculated. The graph gets their values.
    pub async fn replace_calculated(&self, terms: &mut [Id]) -> io::Result<()> {
        self.replaced(terms, true).await
    }
    async fn replaced(&self, terms: &mut [Id], are_calculated: bool) -> io::Result<()> {
        if let Some((spelled, literals)) = &self.literals {
            // bounded: the given terms.
            let mut calculated: Vec<_> = terms.iter().map(|term| term.number()).collect();
            // The input can have the value of one with a datatype that it does not have.
            calculated.retain(|term| match Id::from_number(*term).class().datatype() {
                Some(RdfMappedDatatype::Selected(_)) => true,
                Some(datatype) => spelled.datatypes.contains(datatype),
                None => false,
            });
            calculated.sort_unstable();
            calculated.dedup();
            let known = self.known((spelled, literals), &calculated).await?;
            if are_calculated && let Some(named) = self.handle.0.named.get() {
                let new = calculated
                    .into_iter()
                    .filter(|one| !known.contains_key(one));
                self.asked.write_calculated(new, named);
            }
            for term in &mut *terms {
                if let Some(literal) = known.get(&term.number()) {
                    *term = Id::from_number(*literal);
                }
            }
        }
        if let Some(renames) = &self.renames {
            let numbers = terms.iter().map(|term| term.number()).collect();
            let names = Lookup::table(renames, numbers).await?;
            for term in terms {
                *term = Id::from_number(names.of(term.number()));
            }
        }
        Ok(())
    }
    /// The first literal of the graph with the value of each of some literals, if it has one.
    async fn known(
        &self,
        (spelled, literals): (&Spelled, &GraphLiterals),
        calculated: &[u64],
    ) -> io::Result<HashMap<u64, u64>> {
        // bounded: the given literals.
        let mut found = HashMap::new();
        if calculated.is_empty() || literals.terms.is_empty() {
            return Ok(found);
        }
        let lexicon = &self.handle.0.lexicon;
        let (mut values, mut others) = (Values::new(lexicon), Values::new(lexicon));
        values.expect(calculated.iter().copied()).await?;
        // bounded: the given literals.
        let mut hashes = Vec::with_capacity(calculated.len());
        for literal in calculated {
            hashes.extend(values.hash(*literal).await?.map(|hash| [hash, *literal]));
        }
        hashes.sort_unstable();
        let mut same = spelled.hashed.cursor();
        for [hash, literal] in hashes {
            let value = values.read(literal).await?;
            same.restart([hash, 0]..=[hash, u64::MAX]);
            'rows: while let Some(rows) = same.next().await? {
                for [_, other] in rows {
                    let mut in_graph = literals.terms.range([*other]..=[*other]);
                    if in_graph.fill().await?.is_none() {
                        continue;
                    }
                    let is_same = *other == literal || {
                        others.expect(std::iter::once(*other)).await?;
                        value.is_some() && others.read(*other).await? == value
                    };
                    if is_same {
                        found.insert(literal, *other);
                        break 'rows;
                    }
                }
            }
        }
        Ok(found)
    }
}
