//! Writes terms as N-Triples text, the form of the dictionary.
use rdf_line_codec::{
    IriView, LanguageView, LineEncoder, LiteralView, ObjectView, RdfVersion, WriteError,
};
use rdf_structural_model::{BlankNodeId, Literal, LiteralFacets, Subject, Term, Triple};
use std::{
    fmt::{self, Write as _},
    io,
    num::NonZeroUsize,
};

/// How the blank nodes of a source are named, so that those of others have other names.
#[derive(Clone, Copy)]
pub(in crate::cli) enum BlankLabels {
    /// As they are, for text that has the names already.
    Kept,
    /// Those of an input, by its place on the command line.
    Input(usize),
}
impl BlankLabels {
    /// What a label of the Turtle reader starts with if the document has none, such as for
    /// `[ ]`. The rest is a number. No document can write such a label.
    const IMPLIED: &str = "[]";

    fn write(self, node: &BlankNodeId<&str>, text: &mut TermText) -> fmt::Result {
        let label = node.label();
        match (self, label.strip_prefix(Self::IMPLIED)) {
            (Self::Input(input), None) => write!(text, "_:input{input}_{label}"),
            // No name of a labelled node starts like this.
            (Self::Input(input), Some(number)) => write!(text, "_:implied{input}_{number}"),
            (Self::Kept, _) => write!(text, "_:{label}"),
        }
    }
}

/// The text of one term, which refuses to grow beyond a cap.
pub(in crate::cli) struct TermText {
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
        io::Error::other("term byte limit exceeded")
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
