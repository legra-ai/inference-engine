//! Shared line syntax to the CLI's existing scratch term representation.
use super::{
    args::{Args, Format},
    codec_io::Blocking,
    db::{State, Work},
};
use iri_rfc3987::Iri;
use rdf_line_codec::{LineSyntax, RdfVersion, RecordReader};
use rdf_structural_model as model;
use std::{
    io::{self, Read},
    num::NonZeroUsize,
};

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

pub(super) fn load(
    state: &mut State,
    source: impl Read + Unpin,
    format: Format,
    scope: usize,
    args: &Args,
    work: &Work,
) -> anyhow::Result<()> {
    // The physical record cannot exceed the existing document byte budget. There
    // is no extra user-visible limit and no document-sized blank-node map.
    let limit = NonZeroUsize::new(usize::try_from(args.max_document_bytes.get())?)
        .expect("nonzero document budget");
    let scope_iri = Iri::parse_owned(format!("urn:inference-engine:input:{scope}"))
        .map_err(|(error, _)| error)?;
    let syntax = LineSyntax::new(
        scope_iri.clone(),
        RdfVersion::V12,
        args.max_depth.get() as usize,
    );
    let terms = Terms { scope: &scope_iri };
    let mut reader = RecordReader::new(Blocking(source), limit);
    // load runs inside execute's spawn_blocking worker. Await exactly one quad,
    // then finish its storage/output writes before asking the codec for another.
    loop {
        let quad = tokio::runtime::Handle::current().block_on(async {
            let quad = match format {
                Format::Nt => syntax
                    .next_ntriple(&mut reader)
                    .await?
                    .map(|triple| model::Quad::new(triple, model::GraphName::Default)),
                Format::Nq => syntax.next_nquad(&mut reader).await?,
                _ => unreachable!("line reader requires a line format"),
            };
            Ok::<_, rdf_line_codec::LineError>(quad)
        })?;
        let Some(quad) = quad else {
            break;
        };
        let quad = super::input::scoped(terms.quad(&quad)?, scope, args.max_depth.get())?;
        super::input::store(state, quad, args, work)?;
    }
    Ok(())
}
