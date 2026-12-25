//! The constants of rules as terms of the data.
use crate::engine::{
    datatypes::Mentions,
    rdf::{BlankLabels, TermSyntax},
    store::{EncodedTerm, TermLimits},
};
use crate::reasoning::{RuleConstant, RuleProgram};
use std::{
    fmt::{self, Write as _},
    io,
};

/// A term that a rule names.
pub(crate) struct NamedTerm {
    /// In N-Triples syntax.
    text: String,
    mentions: Mentions,
}
impl NamedTerm {
    /// # Errors
    /// The constant is no RDF term, such as a triple term with a literal as its subject.
    pub fn new(constant: &RuleConstant) -> io::Result<Self> {
        let mut text = String::new();
        Self::write(constant, &mut text).map_err(io::Error::other)?;
        let mut bytes = text.clone().into_bytes();
        let syntax = TermSyntax::new();
        let term = syntax
            .term(&mut bytes)
            .map_err(|_| io::Error::other(format!("{constant} is no term of RDF")))?;
        let mentions = Mentions::of(&term);
        Ok(Self { text, mentions })
    }
    fn write(constant: &RuleConstant, text: &mut String) -> fmt::Result {
        match constant {
            RuleConstant::Iri(iri) => write!(text, "<{}>", iri.as_str()),
            RuleConstant::Literal(_) => write!(text, "{constant}"),
            // Labels of an input start with `input` or `implied`, and those of a closure with
            // `rdfs`.
            RuleConstant::BlankNode(label) => {
                write!(text, "_:rules_{}", label.as_str().replace('#', "."))
            }
            RuleConstant::Triple(parts) => {
                text.push_str("<<( ");
                for part in parts.iter() {
                    Self::write(part, text)?;
                    text.push(' ');
                }
                text.push_str(")>>");
                Ok(())
            }
        }
    }
    pub fn encoded(&self, limits: TermLimits) -> io::Result<EncodedTerm> {
        let mut text = self.text.clone().into_bytes();
        let syntax = TermSyntax::new();
        // This writes each language tag and `xsd:string` as the input has them.
        EncodedTerm::new(&syntax.term(&mut text)?, BlankLabels::Kept, limits)
    }
    const fn mentions(&self) -> Mentions {
        self.mentions
    }
}
impl Mentions {
    /// What the rules mention, and what the values that they calculate can have as their
    /// datatype without that.
    pub fn of_program(program: &RuleProgram) -> io::Result<Self> {
        let mut mentions = Self::default();
        for constant in program.constants() {
            mentions = mentions.with(NamedTerm::new(constant)?.mentions());
        }
        for name in program.calculated_datatypes() {
            let iri = format!("http://www.w3.org/2001/XMLSchema#{name}");
            mentions = mentions.with(Self::of_iri(&iri));
        }
        Ok(mentions)
    }
}
