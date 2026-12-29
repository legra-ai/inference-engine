//! Writes terms as N-Triples text, the form of the dictionary.
use super::TermSyntax;
use crate::engine::Limit;
use rdf_line_codec::{
    IriView, LanguageView, LineEncoder, LiteralView, ObjectView, RdfVersion, WriteError,
};
use rdf_structural_model::{
    BlankNodeId, BlankNodeLabel, Literal, LiteralFacets, Subject, Term, Triple,
};
use std::{
    fmt::{self, Write as _},
    io,
    num::NonZeroUsize,
};

/// How the blank nodes of a source are named, so that those of others have other names.
#[derive(Clone, Copy)]
pub(crate) enum BlankLabels {
    /// As they are, for text that has the names already.
    Kept,
    /// Those of a source, by its number. Each one is the name of the node there, whatever it
    /// looks like: N-Triples has no nodes without a name.
    Input(usize),
    /// Those that a reader of Turtle or `TriG` gave, by the number of the source. The reader
    /// makes labels for nodes without a name, such as `[ ]`.
    Document(usize),
}
impl BlankLabels {
    fn write(self, node: &BlankNodeId<&str>, text: &mut impl fmt::Write) -> fmt::Result {
        text.write_str("_:")?;
        self.write_label(node.label(), text)
    }
    fn write_label(self, label: &str, text: &mut impl fmt::Write) -> fmt::Result {
        match self {
            Self::Kept => text.write_str(label),
            Self::Input(input) => write!(text, "input{input}_{label}"),
            Self::Document(input) => match BlankNodeLabel::document_label(label) {
                Some(own) => write!(text, "input{input}_{own}"),
                // No name of a labelled node starts like this.
                None => {
                    let number = label
                        .strip_prefix(BlankNodeLabel::RESERVED)
                        .unwrap_or(label);
                    write!(text, "implied{input}_{number}")
                }
            },
        }
    }
    /// The label of the dictionary for one of the source.
    pub fn label(self, label: &str) -> String {
        let mut text = String::new();
        self.write_label(label, &mut text)
            .expect("a string takes everything");
        text
    }
    /// The number of the source and the label there, for a label that [`Self::Input`] gave.
    /// `None` for a node that the engine made.
    pub fn input_of(label: &str) -> Option<(usize, &str)> {
        let (number, label) = label.strip_prefix("input")?.split_once('_')?;
        Some((number.parse().ok()?, label))
    }
    /// Whether N-Triples has a syntax for the label, behind the name of a source.
    pub fn can_write(label: &str) -> bool {
        let is_name = |c: char| c == '_' || c == '-' || c.is_ascii_alphanumeric();
        if label.chars().all(is_name) {
            return !label.is_empty();
        }
        // The parser knows which others there are.
        let text = format!("_:n{label}");
        let node = TermSyntax::new().owned(&text);
        matches!(node, Ok(Term::BlankNode(node)) if node.label().len() == label.len() + 1)
    }
}

/// The text of one term, which refuses to grow beyond a cap.
pub(crate) struct TermText {
    text: String,
    cap: usize,
}
impl fmt::Write for TermText {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        if part.len() > self.cap.saturating_sub(self.text.len()) {
            return Err(fmt::Error);
        }
        self.text.push_str(part);
        Ok(())
    }
}
impl TermText {
    /// # Errors
    /// The text has more than `cap` bytes.
    pub fn new(term: &Term<&str>, labels: BlankLabels, cap: usize) -> io::Result<Self> {
        let mut text = Self::empty(cap);
        let written = text.term(term, labels);
        written.map(|()| text).map_err(|_| Self::too_long())
    }
    pub fn of_subject(
        subject: &Subject<&str>,
        labels: BlankLabels,
        cap: usize,
    ) -> io::Result<Self> {
        let mut text = Self::empty(cap);
        let written = text.subject(subject, labels);
        written.map(|()| text).map_err(|_| Self::too_long())
    }
    pub fn of_iri(iri: &str, cap: usize) -> io::Result<Self> {
        let mut text = Self::empty(cap);
        let written = write!(text, "<{iri}>");
        written.map(|()| text).map_err(|_| Self::too_long())
    }
    pub fn of_literal(literal: &Literal<&str>, cap: usize) -> io::Result<Self> {
        let mut text = Self::empty(cap);
        let written = text.literal(literal);
        written.map(|()| text).map_err(|_| Self::too_long())
    }
    pub fn into_string(self) -> String {
        self.text
    }
    const fn empty(cap: usize) -> Self {
        Self {
            text: String::new(),
            cap,
        }
    }
    fn too_long() -> io::Error {
        Limit::TermBytes.into()
    }
    fn subject(&mut self, subject: &Subject<&str>, labels: BlankLabels) -> fmt::Result {
        match subject {
            Subject::Iri(iri) => write!(self, "<{iri}>"),
            Subject::BlankNode(node) => labels.write(node, self),
            Subject::Extension(never) => match *never {},
        }
    }
    /// Without recursion, as triple terms can be deep.
    fn term(&mut self, term: &Term<&str>, labels: BlankLabels) -> fmt::Result {
        let mut term = term;
        let mut open = 0;
        while let Term::Triple(triple) = term {
            self.write_str("<<( ")?;
            self.start_of(triple, labels)?;
            term = triple.object();
            open += 1;
        }
        match term {
            Term::Iri(iri) => write!(self, "<{iri}>")?,
            Term::BlankNode(node) => labels.write(node, self)?,
            Term::Literal(literal) => self.literal(literal)?,
            Term::Triple(_) => unreachable!("the loop ends at another term"),
            Term::Extension(never) => match *never {},
        }
        (0..open).try_for_each(|_| self.write_str(" )>>"))
    }
    fn start_of(&mut self, triple: &Triple<&str>, labels: BlankLabels) -> fmt::Result {
        self.subject(triple.subject(), labels)?;
        write!(self, " <{}> ", triple.predicate())
    }
    fn literal(&mut self, literal: &Literal<&str>) -> fmt::Result {
        let Some(rest) = NonZeroUsize::new(self.cap.saturating_sub(self.text.len())) else {
            return Err(fmt::Error);
        };
        let metadata = literal.metadata();
        let value = literal.lexical();
        let view = match metadata.facets() {
            LiteralFacets::None => {
                let datatype = IriView::new_unchecked(metadata.datatype().as_str());
                LiteralView::typed(value, datatype).map_err(|_| fmt::Error)?
            }
            LiteralFacets::Language(language) => {
                LiteralView::language_tagged(value, LanguageView::new_unchecked(language.as_str()))
            }
            LiteralFacets::Directional {
                language,
                direction,
            } => {
                let language = LanguageView::new_unchecked(language.as_str());
                LiteralView::directional(value, language, *direction)
            }
        };
        let mut bytes = std::mem::take(&mut self.text).into_bytes();
        let encoder = LineEncoder::new(RdfVersion::V12, rest, 0);
        let written = encoder.encode_term(ObjectView::Literal(view), &mut bytes);
        self.text = String::from_utf8(bytes).map_err(|_| fmt::Error)?;
        written.map_err(|_: WriteError| fmt::Error)
    }
}
