//! Messages to the storage thread.
use super::row::{Position, RowKey, Selection};
use crate::cli::{
    datatypes::Mentions,
    finding::{Finding, FindingCounts},
    id::{GraphId, Id, TermClass},
    metadata::Metadata,
};
use oxrdf::Term;
use std::{
    fmt::{self, Write as _},
    io,
    ops::Range,
};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};

const CONTAINER_PREFIX: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#_";

/// The answer to one question, or why storage could not give it.
pub(super) type Reply<T> = oneshot::Sender<io::Result<T>>;

/// Text that refuses to grow beyond a cap.
struct Capped {
    text: String,
    cap: usize,
}
impl fmt::Write for Capped {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        if part.len() > self.cap.saturating_sub(self.text.len()) {
            return Err(fmt::Error);
        }
        self.text.push_str(part);
        Ok(())
    }
}

/// The dictionary form of one term: N-Triples syntax and what it is.
pub(in crate::cli) struct EncodedTerm {
    pub class: TermClass,
    pub text: String,
    pub mentions: Mentions,
}
impl EncodedTerm {
    pub fn new(term: &Term, cap: usize) -> io::Result<Self> {
        let class = match term {
            Term::NamedNode(iri) if iri.as_str().starts_with(CONTAINER_PREFIX) => {
                TermClass::ContainerIri
            }
            Term::NamedNode(_) => TermClass::Iri,
            Term::BlankNode(_) => TermClass::Blank,
            Term::Triple(_) => TermClass::Triple,
            Term::Literal(literal) => {
                TermClass::Literal(Mentions::datatype(literal.datatype().as_str()))
            }
        };
        let mut text = Capped {
            text: String::new(),
            cap,
        };
        write!(text, "{term}").map_err(|_| io::Error::other("term byte limit exceeded"))?;
        Ok(Self {
            class,
            text: text.text,
            mentions: Mentions::of(term),
        })
    }
    /// A blank node made by a closure.
    pub fn witness(label: &str) -> io::Result<Self> {
        let blank = oxrdf::BlankNode::new(label).map_err(io::Error::other)?;
        Ok(Self {
            class: TermClass::Witness,
            text: blank.to_string(),
            mentions: Mentions::default(),
        })
    }
}

/// One parsed statement of the input.
pub(in crate::cli) struct Assertion {
    pub triple: [EncodedTerm; 3],
    pub graph: Option<EncodedTerm>,
}
impl Assertion {
    pub fn bytes(&self) -> usize {
        self.triple
            .iter()
            .chain(&self.graph)
            .map(|term| term.text.len())
            .sum()
    }
}

/// Final counts of one successful run.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) struct Statistics {
    pub asserted: u64,
    pub inferred: u64,
    pub emitted: u64,
    pub omitted: u64,
    /// Inferred facts left out because they hold in every graph.
    pub hidden: u64,
    pub metadata: u64,
    pub findings: FindingCounts,
}

/// One cursor: what it selects, how far it got and where its rows go.
///
/// It travels with each demand and comes back after the rows that answer it, so
/// storage keeps nothing for a reader that stops reading.
pub(super) struct Reading {
    pub selection: Selection,
    /// Rows stored at these positions are visible to the cursor.
    pub visible: Range<Position>,
    pub after: Option<RowKey>,
    pub rows: mpsc::Sender<io::Result<Delivery>>,
}
/// What a cursor receives.
pub(super) enum Delivery {
    Row([Id; 3]),
    /// The demanded rows were delivered and there can be more.
    More(Reading),
    End,
}

pub(super) enum Request {
    /// Store one input statement. The permit bounds the text waiting here.
    Assert(Assertion, #[allow(dead_code)] OwnedSemaphorePermit),
    /// Input has ended; asserted rows no longer need prompt output.
    InputEnd,
    /// Store one inferred triple if it is new, and answer whether it was.
    Insert(GraphId, [Id; 3], Option<Reply<bool>>),
    Contains(GraphId, [Id; 3], Reply<bool>),
    /// The position after the last row of every earlier request.
    Position(Reply<Position>),
    /// Deliver up to the given number of rows.
    Read(Reading, usize),
    Resolve(EncodedTerm, Reply<Id>),
    Text(Id, Reply<String>),
    Components(Id, Reply<[Id; 3]>),
    /// The datatypes that one graph mentions, or all graphs together.
    Mentions(Option<GraphId>, Reply<Mentions>),
    NextGraph(Option<GraphId>, Reply<Option<GraphId>>),
    /// Keep one finding, unless it is known.
    Report(Finding),
    /// Write one stored triple to the output.
    Publish(GraphId, [Id; 3]),
    Finish(Option<Box<Metadata>>, Reply<Statistics>),
}
