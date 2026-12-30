//! Reads the documents of a question.
use super::conformance_support::Document;
use owl2_conformance::conformance_core::{judge::Answer, product::Question};
use rdf_structural_model::Quad;

/// The statements of a premise and of all that it imports.
#[derive(Default)]
pub struct Premise {
    // bounded: a test case.
    statements: Vec<Quad>,
}
impl Premise {
    /// Read all documents that the premise is made of.
    pub async fn read(question: &Question) -> Result<Self, Answer> {
        let mut read = Self::default();
        for (number, document) in question.sources().into_iter().enumerate() {
            let statements = Document::statements(document, number).await?;
            read.statements.extend(statements);
        }
        Ok(read)
    }
    pub fn statements(&self) -> &[Quad] {
        &self.statements
    }
    pub fn into_statements(self) -> Vec<Quad> {
        self.statements
    }
}
