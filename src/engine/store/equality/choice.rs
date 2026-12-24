//! Chooses the term of each class that an output shows.
use super::{
    super::{Env, service::Handle, tasks::Tasks, texts::TextReader},
    Pairs,
};
use crate::engine::id::{Id, TermClass};
use sort_governor::{ColumnCursor, ColumnSession};
use std::{io, ops::Bound};

type PairSession = ColumnSession<[u64; 2], 2, Env>;

/// Terms in the order of preference. The text decides between terms of one kind, so
/// the choice does not depend on the order of the input.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    /// A name of RDF, RDFS, OWL or XSD.
    Standard,
    Iri,
    Blank,
    /// It cannot be a subject, so it is no name of a class with other terms.
    Literal,
}
impl Kind {
    const SPACES: [&str; 4] = [
        "<http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "<http://www.w3.org/2000/01/rdf-schema#",
        "<http://www.w3.org/2002/07/owl#",
        "<http://www.w3.org/2001/XMLSchema#",
    ];
    /// `None` for a triple term.
    fn of(term: Id, text: &str) -> Option<Self> {
        match term.class() {
            TermClass::Iri if !Self::SPACES.iter().any(|space| text.starts_with(space)) => {
                Some(Self::Iri)
            }
            TermClass::Iri | TermClass::ContainerIri => Some(Self::Standard),
            TermClass::Blank | TermClass::Witness => Some(Self::Blank),
            class if class.is_literal() => Some(Self::Literal),
            _ => None,
        }
    }
}

/// The best term so far of one class.
struct Best {
    class: u64,
    name: u64,
    kind: Kind,
    text: String,
}
pub(super) struct Choice {
    reader: TextReader,
    /// Terms whose texts are read together.
    batch: usize,
}
impl Choice {
    /// The best term of each class: first those of each part of the members, and then
    /// the best of these.
    pub async fn best(handle: &Handle, members: &Pairs) -> io::Result<Pairs> {
        /// Members that one task compares.
        const PART: u64 = 16 * 1024;
        type Part = (Bound<[u64; 2]>, Bound<[u64; 2]>);
        let env = &handle.0.env;
        let mut found = env.sort();
        let parts = members.split(.., PART).into_iter();
        let empty = found.fork();
        let mut tasks = Tasks::new(env.budget.workers(), parts, |part: Part| {
            Self::new(handle).of(members.range(part), empty.fork())
        });
        while let Some(part) = tasks.next().await? {
            found.join(part).await?;
        }
        drop(tasks);
        let found = found.finish().await?;
        let last = Self::new(handle).of(found.cursor(), env.sort());
        Ok(last.await?.finish().await?)
    }
    fn new(handle: &Handle) -> Self {
        Self {
            batch: handle.0.env.budget.texts(),
            reader: TextReader::new(handle.0.lexicon.texts()),
        }
    }
    async fn of(
        mut self,
        mut rows: ColumnCursor<[u64; 2], 2, Env>,
        mut names: PairSession,
    ) -> io::Result<PairSession> {
        let mut best: Option<Best> = None;
        while let Some(found) = rows.fill().await? {
            let count = found.len().min(self.batch);
            // bounded: `batch` rows.
            let mut chosen = Vec::new();
            let terms = found[..count].iter().map(|[_, term]| *term);
            self.reader.fetch(terms.map(Id::from_number)).await?;
            for [class, term] in &found[..count] {
                let ended = best.take_if(|best| best.class != *class);
                chosen.extend(ended.map(|best| [best.class, best.name]));
                self.compare(&mut best, *class, *term).await?;
            }
            names.extend(&chosen).await?;
            rows.consume(count);
        }
        if let Some(best) = best {
            names.extend(&[[best.class, best.name]]).await?;
        }
        names.flush().await?;
        Ok(names)
    }
    async fn compare(&mut self, best: &mut Option<Best>, class: u64, name: u64) -> io::Result<()> {
        let term = Id::from_number(name);
        if Kind::of(term, "").is_none() {
            return Ok(());
        }
        let text = self.reader.get(term).await?;
        let Some(kind) = Kind::of(term, text) else {
            return Ok(());
        };
        if best
            .as_ref()
            .is_none_or(|best| (kind, text) < (best.kind, &best.text))
        {
            *best = Some(Best {
                class,
                name,
                kind,
                text: text.to_owned(),
            });
        }
        Ok(())
    }
}
