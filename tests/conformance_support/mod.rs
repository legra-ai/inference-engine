//! What a plug-in for a conformance suite needs to read documents and to give facts.
use owl2_conformance::conformance_core::{
    index::MediaType,
    judge::{Answer, ProductErrorKind},
    product::{Input, ProductIdentity},
    suite::DocumentReader,
};
use oxrdf::Triple;
use oxrdfio::{RdfFormat, RdfParser, TokioAsyncReaderQuadParser};
#[cfg(feature = "engine")]
mod sender;
#[cfg(feature = "engine")]
mod statements;
#[cfg(feature = "engine")]
#[allow(unused_imports, reason = "not each plug-in uses all of it")]
pub use sender::{NotTaken, Sender};

/// The name and the version of the engine.
pub fn identity() -> ProductIdentity {
    ProductIdentity {
        name: env!("CARGO_PKG_NAME").to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        iri: None,
    }
}

/// A document of a question, read fact by fact. The engine itself takes facts, not documents.
pub struct Document(TokioAsyncReaderQuadParser<DocumentReader>);
impl Document {
    /// Whether the tests can read the syntax.
    pub fn is_readable(media_type: &MediaType) -> bool {
        Self::format(media_type).is_some()
    }
    fn format(media_type: &MediaType) -> Option<RdfFormat> {
        let known = [
            RdfFormat::RdfXml,
            RdfFormat::Turtle,
            RdfFormat::NTriples,
            RdfFormat::NQuads,
        ];
        RdfFormat::from_media_type(media_type.as_str()).filter(|format| known.contains(format))
    }
    pub async fn open(document: &Input) -> Result<Self, Answer> {
        let internal = |error: String| Answer::error(ProductErrorKind::Internal, error);
        let Some(format) = Self::format(document.media_type()) else {
            return Err(internal(format!("{} is not read", document.media_type())));
        };
        let mut parser = RdfParser::from_format(format);
        if let Some(base) = document.base() {
            let with_base = parser.with_base_iri(base.as_str());
            parser = with_base.map_err(|error| Self::syntax(&error))?;
        }
        let source = document.open().await;
        let source = source.map_err(|error| internal(error.to_string()))?;
        Ok(Self(parser.for_tokio_async_reader(source)))
    }
    /// The next fact, or none at the end. All of them are in the default graph.
    pub async fn next(&mut self) -> Result<Option<Triple>, Answer> {
        let quad = self.0.next().await.transpose();
        let quad = quad.map_err(|error| Self::syntax(&error))?;
        if let Some(quad) = quad
            .as_ref()
            .filter(|quad| !quad.graph_name.is_default_graph())
        {
            let why = format!("facts in the graph {}", quad.graph_name);
            return Err(Answer::Unsupported(why));
        }
        Ok(quad.map(Triple::from))
    }
    /// The answer when the text is not in the syntax.
    pub fn syntax(error: &impl ToString) -> Answer {
        Answer::error(ProductErrorKind::Syntax, error.to_string())
    }
}
