//! The one term of each class that a linked or compact output shows.
use super::{
    super::{
        Env,
        service::Handle,
        tasks::Tasks,
        texts::{TextReader, Texts},
    },
    Classes, Pairs,
};
use crate::cli::id::{Id, TermClass};
use sort_governor::{ColumnCursor, ColumnSession};
use std::{io, ops::Bound, sync::Arc};

type PairSession = ColumnSession<[u64; 2], 2, Env>;

/// The terms to write for each representative that stands for several.
pub(super) struct Shown {
    pub members: Pairs,
    /// The term that is written of a class, and each other one.
    pub links: Pairs,
}
impl Shown {
    /// The term that is written of the class with this representative, if it has one.
    pub async fn name(&self, class: u64) -> io::Result<u64> {
        let mut rows = self.members.range([class, 0]..=[class, u64::MAX]);
        Ok(rows.fill().await?.map_or(class, |rows| rows[0][1]))
    }
    /// Every member.
    pub async fn all(handle: &Handle, classes: &Classes) -> io::Result<Self> {
        let env = &handle.0.env;
        Ok(Self {
            members: classes.members(env).await?,
            links: env.sort_few().finish().await?,
        })
    }
    /// One name for each class. A class of only literals and triple terms has none,
    /// since these cannot be a subject, and keeps all its members.
    pub async fn names(handle: &Handle, classes: &Classes) -> io::Result<Self> {
        let env = &handle.0.env;
        let all = classes.members(env).await?;
        let names = Self::choose(handle, &all).await?;
        let (mut members, mut links) = (env.sort(), env.sort());
        let mut names = names.cursor();
        let mut rows = all.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let (mut kept, mut others) = (Vec::new(), Vec::new());
            for [class, term] in rows {
                match names.seek(&[*class, 0]).await? {
                    Some([[named, name], ..]) if named == class => {
                        kept.extend((name == term).then_some([*class, *name]));
                        others.extend((name != term).then_some([*name, *term]));
                    }
                    _ => kept.push([*class, *term]),
                }
            }
            members.extend(&kept).await?;
            links.extend(&others).await?;
        }
        Ok(Self {
            members: members.finish().await?,
            links: links.finish().await?,
        })
    }
    /// The best name of each class: first those of each part of the members, and then
    /// the best of these.
    async fn choose(handle: &Handle, members: &Pairs) -> io::Result<Pairs> {
        /// Members that one task compares.
        const PART: u64 = 16 * 1024;
        let env = &handle.0.env;
        let mut found = env.sort();
        let parts = members.split(.., PART).into_iter();
        let empty = found.fork();
        type Part = (Bound<[u64; 2]>, Bound<[u64; 2]>);
        let mut tasks = Tasks::new(env.budget.workers(), parts, |part: Part| {
            Choice::new(handle).of(members.range(part), empty.fork())
        });
        while let Some(part) = tasks.next().await? {
            found.join(part).await?;
        }
        drop(tasks);
        let found = found.finish().await?;
        let last = Choice::new(handle).of(found.cursor(), env.sort());
        Ok(last.await?.finish().await?)
    }
}

/// Names in the order of preference. The text decides between names of one kind, so
/// the choice does not depend on the order of the input.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    /// A name of RDF, RDFS, OWL or XSD.
    Standard,
    Iri,
    Blank,
}
impl Kind {
    const SPACES: [&str; 4] = [
        "<http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "<http://www.w3.org/2000/01/rdf-schema#",
        "<http://www.w3.org/2002/07/owl#",
        "<http://www.w3.org/2001/XMLSchema#",
    ];
    /// `None` for a term that cannot be a subject.
    fn of(term: Id, text: &str) -> Option<Self> {
        match term.class() {
            TermClass::Iri if !Self::SPACES.iter().any(|space| text.starts_with(space)) => {
                Some(Self::Iri)
            }
            TermClass::Iri | TermClass::ContainerIri => Some(Self::Standard),
            TermClass::Blank | TermClass::Witness => Some(Self::Blank),
            _ => None,
        }
    }
}

/// The best name so far of one class.
struct Best {
    class: u64,
    name: u64,
    kind: Kind,
    text: String,
}
struct Choice {
    texts: Arc<Texts>,
    reader: TextReader,
    /// Terms whose texts are read together.
    batch: usize,
}
impl Choice {
    fn new(handle: &Handle) -> Self {
        /// What the encoded chunk with the text of a term takes on disk, about.
        const TERM_BYTES: usize = 1024;
        let texts = handle.0.lexicon.texts().clone();
        Self {
            batch: (handle.0.env.budget.text_bytes() / TERM_BYTES).max(1),
            reader: TextReader::new(&texts),
            texts,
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
            self.expect(&found[..count]).await?;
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
    async fn expect(&mut self, rows: &[[u64; 2]]) -> io::Result<()> {
        // The texts of the rows before make room first.
        self.reader.expect(&Arc::default());
        // bounded: `batch` terms.
        let terms: Vec<Id> = rows
            .iter()
            .map(|[_, term]| Id::from_number(*term))
            .collect();
        self.reader
            .expect(&Arc::new(self.texts.fetch(&terms).await?));
        Ok(())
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
