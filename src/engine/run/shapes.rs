//! What shapes say about the data, for the caller.
use super::{
    finding::{Finding, FindingDetails, FindingKind, Severity, ShapeDetails, ViolatedConstraint},
    job::{Failure, Task},
};
use crate::engine::{
    ShapeResult, ShapesApart, ShapesFailure, ShapesRefusal, Unfollowed, Validation,
};
use iri_rfc3987::Iri;
use rdf_structural_model::{GraphName, Term};
use shacl_structural_model as shacl;
use std::io;

impl Task {
    /// The validation with the shapes of the caller, or else with those of the input. Or why
    /// the latter cannot be used, if the run goes on without them.
    pub(super) async fn validation(
        &self,
    ) -> Result<(Option<Validation>, Option<ShapesRefusal>), Failure> {
        let storage = self.storage.clone();
        if let Some(shapes) = &self.shapes {
            let apart = ShapesApart {
                shapes: shapes.clone(),
                unfollowed: Vec::new(),
            };
            return Ok((Validation::with(storage, apart).await?, None));
        }
        match Validation::of_input(storage, self.with_imports).await {
            Ok(validation) => Ok((validation, None)),
            Err(ShapesFailure::Storage(error)) => Err(error.into()),
            Err(ShapesFailure::Refused(refusal)) => {
                let refusal = match refusal {
                    ShapesRefusal::Shape(error) => {
                        ShapesRefusal::Shape(error.renamed(|id| self.decoder.named(id))?)
                    }
                    refusal => refusal,
                };
                if self.needs_shapes {
                    return Err(Failure::Shapes(refusal));
                }
                Ok((None, Some(refusal)))
            }
        }
    }
    /// Deliver what the shapes found.
    pub(super) async fn shape_results(&self, validation: Validation) -> io::Result<()> {
        let validated = validation.finish().await?;
        let mut results = validated.results.read();
        while let Some(result) = results.next().await? {
            self.send(self.shape_result(&result)?).await?;
        }
        for links in &validated.unfollowed {
            self.send(self.not_loaded(links)?).await?;
        }
        Ok(())
    }
    fn shape_result(&self, found: &ShapeResult) -> io::Result<Finding> {
        let shape = found.shape();
        let messages = found.messages();
        let constraint = ViolatedConstraint {
            component: found.component(),
            severity: match shape.severity() {
                shacl::Severity::Violation => Severity::Violation,
                shacl::Severity::Warning => Severity::Warning,
                _ => Severity::Information,
            },
        };
        let path = found.path().map(|path| self.decoder.iri(&path));
        let value = found.value.as_deref().map(|value| self.decoder.term(value));
        Ok(Finding {
            kind: FindingKind::Shape(constraint),
            message: messages
                .first()
                .map(|message| message.lexical().to_owned())
                .unwrap_or_default(),
            details: FindingDetails::Shape(Box::new(ShapeDetails {
                shape: self.decoder.named(shape.id().clone())?,
                severity: shape.severity().clone(),
                messages,
                times: found.times(),
            })),
            focus: self.decoder.term(&found.focus)?,
            path: path.transpose()?,
            value: value.transpose()?,
            contradicts: None,
            statement: None,
            graph: self.graph_name(found.graph.as_deref())?,
        })
    }
    /// That the input has shapes which nothing was checked against.
    pub(super) fn unused_shapes(&self, refusal: ShapesRefusal) -> io::Result<Finding> {
        const SHAPE: &str = "http://www.w3.org/ns/shacl#Shape";
        let (focus, path) = match &refusal {
            ShapesRefusal::Shape(error) => {
                (error.shape().id().clone(), Some(error.property().clone()))
            }
            // It is about all of them.
            ShapesRefusal::TooLarge(_) => {
                let shape: Iri<String> = Iri::parse(SHAPE).map_err(io::Error::other)?.into();
                (Term::Iri(shape), None)
            }
        };
        Ok(Finding {
            kind: FindingKind::UnusedShapes,
            message: format!("No shape of the input was used: {refusal}."),
            details: FindingDetails::UnusedShapes(refusal),
            focus,
            path,
            value: None,
            contradicts: None,
            statement: None,
            graph: GraphName::Default,
        })
    }
    fn not_loaded(&self, links: &Unfollowed) -> io::Result<Finding> {
        let property: Iri<String> = Iri::parse(links.property).map_err(io::Error::other)?.into();
        Ok(Finding {
            kind: FindingKind::WithoutEffect,
            message: links.message(),
            details: FindingDetails::NotLoaded {
                statements: links.count,
            },
            focus: self.decoder.term(&links.subject)?,
            path: Some(property),
            value: Some(self.decoder.term(&links.object)?),
            contradicts: None,
            statement: None,
            graph: self.graph_name(links.graph.as_deref())?,
        })
    }
}
