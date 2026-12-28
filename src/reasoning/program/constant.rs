//! The terms that a rule names.
use crate::sparql_syntax::{BlankNodeLabel, LiteralText, ParseOptions, Parser, SyntaxLimits};
use datalog_structural_model::{Atom, ConstantSymbol, GroundAtom, GroundTerm, Term};
use rdf_structural_model::{Literal, XSD_STRING};
use std::fmt;

/// A term that a rule names, in the terms of RDF.
///
/// A constant of a Datalog program is a text. One that starts with `"` is a literal in
/// N-Triples, one that starts with `_:` a blank node, and every other one an IRI.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum RuleConstant {
    /// An IRI, as the program has it.
    Iri(ConstantSymbol),
    /// A literal.
    Literal(Literal),
    /// A blank node of the rules themselves, such as one of a `DATA` block. It is another
    /// one than each blank node of the graph.
    BlankNode(BlankNodeLabel),
    /// A triple term without variables.
    Triple(Box<[Self; 3]>),
}
impl RuleConstant {
    /// Read the constant of a Datalog program.
    ///
    /// # Errors
    /// The constant, if it is no term.
    pub(crate) fn of(symbol: &ConstantSymbol) -> Result<Self, ConstantSymbol> {
        let text = symbol.as_str();
        if text.starts_with('"') {
            let literal = Self::literal(text).ok_or_else(|| symbol.clone())?;
            return Ok(Self::Literal(literal));
        }
        Ok(match text.strip_prefix("_:") {
            Some(label) => Self::BlankNode(BlankNodeLabel::new(label.to_owned())),
            None => Self::Iri(symbol.clone()),
        })
    }
    /// The literal `true`.
    pub(super) fn truth() -> Self {
        let text = "\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>";
        Self::Literal(Self::literal(text).expect("this is a literal in N-Triples"))
    }
    /// The text, if this is an `xsd:string`.
    pub(super) fn plain_text(&self) -> Option<&str> {
        match self {
            Self::Literal(literal) => {
                let datatype = literal.metadata().datatype().as_str();
                (datatype == XSD_STRING).then(|| literal.lexical())
            }
            _ => None,
        }
    }
    fn literal(text: &str) -> Option<Literal> {
        let limits = SyntaxLimits::standard().with_text_bytes(usize::MAX);
        let options = ParseOptions {
            base: None,
            limits: limits.with_term_bytes(usize::MAX),
        };
        let mut parser = Parser::new(text, &options).ok()?;
        let literal = parser.literal().ok()?;
        parser.at_end().then_some(literal)
    }
    /// The triple term of a rule. `None` if there is something else than constants in it.
    ///
    /// # Errors
    /// The first constant that is no term.
    pub(crate) fn quoted(atom: &Atom) -> Result<Option<Self>, ConstantSymbol> {
        // bounded: the positions of one atom.
        let mut parts = Vec::with_capacity(atom.terms.len());
        for term in &atom.terms {
            let part = match term {
                Term::Constant(symbol) => Some(Self::of(symbol)?),
                Term::TripleTerm(quoted) => Self::quoted(quoted)?,
                // Variables, terms that are made, and kinds that a newer model has.
                _ => None,
            };
            let Some(part) = part else {
                return Ok(None);
            };
            parts.push(part);
        }
        Ok(parts.try_into().ok().map(Self::Triple))
    }
    /// The terms of a fact. `None` if there are not three, or if one is of a kind that a newer
    /// model has.
    ///
    /// # Errors
    /// The first constant that is no term.
    pub(super) fn fact(atom: &GroundAtom) -> Result<Option<Box<[Self; 3]>>, ConstantSymbol> {
        // bounded: the positions of one atom.
        let mut parts = Vec::with_capacity(atom.args.len());
        for term in &atom.args {
            parts.push(if let GroundTerm::Constant(symbol) = term {
                Self::of(symbol)?
            } else if let GroundTerm::TripleTerm(quoted) = term
                && let Some(parts) = Self::fact(quoted)?
            {
                Self::Triple(parts)
            } else {
                return Ok(None);
            });
        }
        Ok(parts.try_into().ok())
    }
}
/// As in N-Triples, except that a blank node can have a label that only rules have.
impl fmt::Display for RuleConstant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Iri(iri) => write!(f, "<{}>", iri.as_str()),
            Self::Literal(literal) => LiteralText(literal).fmt(f),
            Self::BlankNode(label) => write!(f, "_:{}", label.as_str()),
            Self::Triple(parts) => {
                let [s, p, o] = parts.as_ref();
                write!(f, "<<( {s} {p} {o} )>>")
            }
        }
    }
}
