//! Shared line syntax to the CLI's existing scratch term representation.
use super::{
    args::Args,
    datatypes::Mentions,
    format::Format,
    id::TermClass,
    input::Statements,
    store::{Batch, EncodedTerm, LiteralTerm, TermLimits},
};
use iri_rfc3987::Iri;
use rdf_line_codec::{LineSyntax, RdfVersion};
use rdf_reasoning::RdfMappedDatatypeSet;
use rdf_structural_model as model;
use std::{collections::HashMap, io, sync::Arc};

struct Terms<'a> {
    scope: &'a Iri<String>,
}
impl Terms<'_> {
    fn blank(&self, node: &model::BlankNodeId) -> io::Result<oxrdf::BlankNode> {
        if node.scope() != self.scope {
            return Err(io::Error::other(
                "line value escaped its document blank-node scope",
            ));
        }
        oxrdf::BlankNode::new(node.label()).map_err(io::Error::other)
    }
    fn subject(&self, subject: &model::Subject) -> io::Result<oxrdf::NamedOrBlankNode> {
        Ok(match subject {
            model::Subject::Iri(iri) => oxrdf::NamedNode::new(iri.as_str())
                .map_err(io::Error::other)?
                .into(),
            model::Subject::BlankNode(node) => self.blank(node)?.into(),
            model::Subject::Extension(never) => match *never {},
        })
    }
    fn object(&self, object: &model::Term) -> io::Result<oxrdf::Term> {
        Ok(match object {
            model::Term::Iri(iri) => oxrdf::NamedNode::new(iri.as_str())
                .map_err(io::Error::other)?
                .into(),
            model::Term::BlankNode(node) => self.blank(node)?.into(),
            model::Term::Triple(triple) => oxrdf::Term::Triple(Box::new(self.triple(triple)?)),
            model::Term::Literal(literal) => {
                let metadata = literal.metadata();
                let value = literal.lexical();
                match metadata.facets() {
                    model::LiteralFacets::None => oxrdf::Literal::new_typed_literal(
                        value,
                        oxrdf::NamedNode::new(metadata.datatype().as_str())
                            .map_err(io::Error::other)?,
                    ),
                    model::LiteralFacets::Language(language) => {
                        oxrdf::Literal::new_language_tagged_literal(value, language.as_str())
                            .map_err(io::Error::other)?
                    }
                    model::LiteralFacets::Directional {
                        language,
                        direction,
                    } => oxrdf::Literal::new_directional_language_tagged_literal(
                        value,
                        language.as_str(),
                        match direction {
                            model::BaseDirection::Ltr => oxrdf::BaseDirection::Ltr,
                            model::BaseDirection::Rtl => oxrdf::BaseDirection::Rtl,
                        },
                    )
                    .map_err(io::Error::other)?,
                }
                .into()
            }
            model::Term::Extension(never) => match *never {},
        })
    }
    fn triple(&self, triple: &model::Triple) -> io::Result<oxrdf::Triple> {
        Ok(oxrdf::Triple::new(
            self.subject(triple.subject())?,
            oxrdf::NamedNode::new(triple.predicate().as_str()).map_err(io::Error::other)?,
            self.object(triple.object())?,
        ))
    }
    fn quad(&self, quad: &model::Quad) -> io::Result<oxrdf::Quad> {
        let graph = match quad.graph() {
            model::GraphName::Default => oxrdf::GraphName::DefaultGraph,
            model::GraphName::Iri(iri) => oxrdf::NamedNode::new(iri.as_str())
                .map_err(io::Error::other)?
                .into(),
            model::GraphName::BlankNode(node) => self.blank(node)?.into(),
            model::GraphName::Extension(never) => match *never {},
        };
        let triple = self.triple(quad.triple())?;
        Ok(oxrdf::Quad::new(
            triple.subject,
            triple.predicate,
            triple.object,
            graph,
        ))
    }
}

/// Parses parts of one line document, on any worker.
pub(super) struct LineParser {
    args: Arc<Args>,
    format: Format,
    scope: usize,
    scope_iri: Iri<String>,
    syntax: LineSyntax,
    limits: TermLimits,
}
impl LineParser {
    pub fn new(args: Arc<Args>, format: Format, scope: usize) -> anyhow::Result<Self> {
        let scope_iri = Iri::parse_owned(format!("urn:inference-engine:input:{scope}"))
            .map_err(|(error, _)| error)?;
        let depth = args.max_depth.get() as usize;
        Ok(Self {
            syntax: LineSyntax::new(scope_iri.clone(), RdfVersion::V12, depth),
            limits: args.term_limits(),
            args,
            format,
            scope,
            scope_iri,
        })
    }
    /// Parse complete lines. An error ends the batch after the lines before it.
    pub fn parse(&self, lines: &[u8], batch: Batch) -> Batch {
        let mut part = Part {
            parser: self,
            known: HashMap::new(),
            statements: Statements {
                args: &self.args,
                scope: self.scope,
                batch,
            },
        };
        for line in lines.split(|byte| matches!(byte, b'\n' | b'\r')) {
            if let Err(error) = part.line(line) {
                part.statements.batch.fail(error);
                break;
            }
        }
        part.statements.batch
    }
}

/// The parts of a statement without escapes or unusual spacing.
struct Tokens<'a> {
    terms: [&'a str; 4],
    count: usize,
}
impl<'a> Tokens<'a> {
    /// Split a line that has nothing but simple terms with one space after each.
    /// Anything else is for the codec, which also reports the errors.
    fn split(line: &'a str) -> Option<Self> {
        let mut rest = line;
        let mut terms = [""; 4];
        let mut count = 0;
        while rest != "." {
            let end = match rest.as_bytes().first()? {
                b'<' if rest.as_bytes().get(1) != Some(&b'<') => rest.find('>')? + 1,
                b'_' => rest.find(' ')?,
                b'"' if count == 2 => {
                    let close = 1 + rest[1..].find('"')?;
                    let after = &rest[close + 1..];
                    if after.starts_with("^^<") {
                        close + 1 + after.find('>')? + 1
                    } else {
                        close + 1
                    }
                }
                _ => return None,
            };
            *terms.get_mut(count)? = &rest[..end];
            count += 1;
            rest = rest[end..].strip_prefix(' ')?;
        }
        (count >= 3).then_some(Self { terms, count })
    }
}

/// One part of a document while it is parsed.
struct Part<'p> {
    parser: &'p LineParser,
    /// Terms of this part by their syntax.
    // bounded: the terms of one part of the input.
    known: HashMap<Box<str>, u32>,
    statements: Statements<'p>,
}
impl Part<'_> {
    fn line(&mut self, line: &[u8]) -> anyhow::Result<()> {
        if line.is_empty() || self.simple(line)? {
            return Ok(());
        }
        let parser = self.parser;
        let quad = match parser.format {
            Format::Nt => parser
                .syntax
                .parse_ntriple(line)?
                .map(|triple| model::Quad::new(triple, model::GraphName::Default)),
            _ => parser.syntax.parse_nquad(line)?,
        };
        let terms = Terms {
            scope: &parser.scope_iri,
        };
        if let Some(quad) = quad {
            self.statements.state(terms.quad(&quad)?)?;
        }
        Ok(())
    }
    /// Take a line whose terms are all simple. `false` leaves it to the codec.
    fn simple(&mut self, line: &[u8]) -> anyhow::Result<bool> {
        let plain = |byte: &u8| (0x20..0x7f).contains(byte) && *byte != b'\\';
        if !line.iter().all(plain) {
            return Ok(false);
        }
        let line = std::str::from_utf8(line)?;
        let Some(Tokens { terms, count }) = Tokens::split(line) else {
            return Ok(false);
        };
        if count == 4 && self.parser.format == Format::Nt
            || !terms[1].starts_with('<')
            || terms[count - 1].starts_with('"') && count == 4
        {
            return Ok(false);
        }
        let mut found = [0; 4];
        for (found, term) in found.iter_mut().zip(&terms[..count]) {
            let Some(index) = self.term(term)? else {
                return Ok(false);
            };
            *found = index;
        }
        let [s, p, o, g] = found;
        self.statements
            .batch
            .state([s, p, o], (count == 4).then_some(g));
        Ok(true)
    }
    /// The position of a simple term whose dictionary form is known to be the same
    /// as its syntax, but for the scope of a blank node.
    fn term(&mut self, token: &str) -> io::Result<Option<u32>> {
        if let Some(index) = self.known.get(token) {
            return Ok(Some(*index));
        }
        let iri = |token: &str| {
            let iri = token.strip_prefix('<').and_then(|t| t.strip_suffix('>'));
            iri.filter(|iri| Iri::parse(iri).is_ok() && oxrdf::NamedNode::new(*iri).is_ok())
                .map(str::to_owned)
        };
        let term = if let Some(label) = token.strip_prefix("_:") {
            let simple = |byte: u8| byte.is_ascii_alphanumeric();
            if label.is_empty() || !label.bytes().all(simple) {
                return Ok(None);
            }
            let text = format!("_:input{}_{label}", self.parser.scope);
            EncodedTerm {
                class: TermClass::Blank,
                text,
                mentions: Mentions::default(),
                members: RdfMappedDatatypeSet::EMPTY,
            }
        } else if token.starts_with('<') {
            let Some(iri) = iri(token) else {
                return Ok(None);
            };
            EncodedTerm {
                class: TermClass::of_iri(&iri),
                text: token.to_owned(),
                mentions: Mentions::of_iri(&iri),
                members: RdfMappedDatatypeSet::EMPTY,
            }
        } else {
            let (lexical, datatype) = match token.rsplit_once("\"^^") {
                Some((lexical, datatype)) => match iri(datatype) {
                    // These have a form of their own, or are errors.
                    Some(iri) if !Mentions::is_default(&iri) => (lexical, iri),
                    _ => return Ok(None),
                },
                None => {
                    let string = oxrdf::vocab::xsd::STRING.as_str().to_owned();
                    (token.trim_end_matches('"'), string)
                }
            };
            // The token has no escapes, and so its text is the lexical form.
            let lexical = lexical.strip_prefix('"').unwrap_or_default();
            let literal = LiteralTerm::new(&datatype, lexical, self.parser.limits.value);
            EncodedTerm {
                class: literal.class,
                text: token.to_owned(),
                mentions: Mentions::of_iri(&datatype),
                members: literal.members,
            }
        };
        if term.text.len() > self.parser.limits.text {
            return Ok(None);
        }
        let index = self.statements.batch.encoded(&term)?;
        self.known.insert(token.into(), index);
        Ok(Some(index))
    }
}
