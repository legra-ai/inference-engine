//! Reads a document as statements of the engine.
use super::Document;
use iri_rfc3987::Iri;
use owl2_conformance::conformance_core::{
    judge::{Answer, ProductErrorKind},
    product::Input,
};
use oxrdf::Triple;
use rdf_line_codec::{LineSyntax, RdfVersion};
use rdf_structural_model::{GraphName, Quad, Term};

impl Document {
    /// All statements of a document. Blank nodes of two documents are never the same, so each
    /// document of a question has a number of its own.
    // bounded: a test case.
    pub async fn statements(document: &Input, number: usize) -> Result<Vec<Quad>, Answer> {
        let mut document = Self::open(document).await?;
        let internal = |error: String| Answer::error(ProductErrorKind::Internal, error);
        let scope = Iri::parse(format!("urn:document:{number}").as_str()).map(Iri::from);
        let scope = scope.map_err(|error| internal(error.to_string()))?;
        let terms = LineSyntax::new(scope, RdfVersion::V12, 8);
        let mut statements = Vec::new();
        while let Some(Triple {
            subject,
            predicate,
            object,
        }) = document.next().await?
        {
            let text = format!("<<( {subject} {predicate} {object} )>>");
            match terms.parse_term(text.as_bytes()) {
                Ok(Term::Triple(triple)) => {
                    statements.push(Quad::new(*triple, GraphName::Default));
                }
                Ok(_) => return Err(internal(format!("{text} is no triple"))),
                Err(error) => return Err(Self::syntax(&error)),
            }
        }
        Ok(statements)
    }
}
