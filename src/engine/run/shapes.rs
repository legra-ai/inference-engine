//! What shapes say about the data, for the caller.
use super::{
    finding::{Finding, FindingDetails, FindingKind, Severity, ShapeDetails, ViolatedConstraint},
    job::{Failure, Task},
};
use crate::engine::{
    Program, ShapeResult, ShapesApart, ShapesFailure, ShapesOfInput, ShapesRefusal, Unfollowed,
    Validation,
};
use crate::shacl::{Ignored, Purpose};
use iri_rfc3987::Iri;
use rdf_structural_model::{GraphName, Term};
use shacl_structural_model::{self as shacl, ShaclPath};
use std::{borrow::Cow, io};

/// What a run takes from a shapes graph.
#[derive(Default)]
pub(super) struct FoundShapes {
    pub validation: Option<Validation>,
    /// The rules, ready to run.
    pub program: Option<Program>,
    /// What the input has and the run goes on without.
    // bounded: at most the shapes and the rules.
    pub unused: Vec<Unused>,
}
/// Something of a shapes graph that cannot be used.
pub(super) enum Unused {
    Shapes(ShapesRefusal),
    Rules(ShapesRefusal),
}
impl Task {
    /// What a finding about a rule is about, if there is no better term.
    pub(super) const RULE: &str = "http://www.w3.org/ns/shacl#Rule";

    /// Whether the run is only for findings.
    pub(super) fn is_check(&self) -> bool {
        self.wanted.purpose == Purpose::Validation
    }
    /// The shapes and rules of the caller, or else those of the input. A run for findings does
    /// not go on without some of them.
    pub(super) async fn shacl(&self, apart: Option<ShapesApart>) -> Result<FoundShapes, Failure> {
        let storage = &self.storage;
        let mut found = FoundShapes::default();
        if let Some(mut apart) = apart {
            if let Some(rules) = apart.rules.take() {
                found.program = Some(rules.start(storage).await?);
            }
            let has_program = found.program.is_some();
            let validation = Validation::with(storage.clone(), apart, &self.view, has_program);
            found.validation = validation.await.map_err(|failure| match failure {
                ShapesFailure::Storage(error) => error.into(),
                ShapesFailure::Refused(refusal) => Failure::Shapes(refusal),
            })?;
            return Ok(found);
        }
        let (rules, shapes) = ShapesOfInput::read(storage, &self.wanted).await?.apart();
        match rules {
            Ok(Some(rules)) => found.program = Some(rules.start(storage).await?),
            Ok(None) => {}
            Err(refusal) => found.unused.push(Unused::Rules(self.without(refusal)?)),
        }
        let (has_program, with_imports) = (found.program.is_some(), self.with_imports);
        let storage = storage.clone();
        match Validation::of_input(storage, shapes, with_imports, &self.view, has_program).await {
            Ok(validation) => found.validation = validation,
            Err(ShapesFailure::Storage(error)) => return Err(error.into()),
            Err(ShapesFailure::Refused(refusal)) => {
                found.unused.push(Unused::Shapes(self.without(refusal)?));
            }
        }
        Ok(found)
    }
    /// The same refusal with the names of the caller, if the run can go on.
    fn without(&self, refusal: ShapesRefusal) -> Result<ShapesRefusal, Failure> {
        let refusal = match refusal {
            ShapesRefusal::Shape(error) => {
                ShapesRefusal::Shape(error.renamed(|id| self.decoder.named(id))?)
            }
            refusal => refusal,
        };
        match self.is_check() {
            true => Err(Failure::Shapes(refusal)),
            false => Ok(refusal),
        }
    }
    /// Deliver what the shapes found.
    pub(super) async fn shape_results(&self, validation: Validation) -> Result<(), Failure> {
        let is_apart = validation.is_apart();
        let validated = match validation.finish().await {
            Ok(validated) => validated,
            Err(ShapesFailure::Storage(error)) => return Err(error.into()),
            Err(ShapesFailure::Refused(refusal)) => {
                let refusal = self.without(refusal)?;
                if is_apart {
                    return Err(Failure::Shapes(refusal));
                }
                return Ok(self.send(self.unused(Unused::Shapes(refusal))?).await?);
            }
        };
        let mut results = validated.results.read();
        while let Some(result) = results.next().await? {
            self.send(self.shape_result(&result)?).await?;
        }
        for links in &validated.unfollowed {
            self.send(self.not_loaded(links)?).await?;
        }
        for ignored in &validated.ignored {
            self.send(self.ignored(ignored)?).await?;
        }
        Ok(())
    }
    fn shape_result(&self, found: &ShapeResult) -> io::Result<Finding> {
        let shape = found.shape();
        let messages = found.messages();
        let constraint = ViolatedConstraint {
            component: found.component().to_owned(),
            severity: match found.severity() {
                shacl::Severity::Violation => Severity::Violation,
                shacl::Severity::Warning => Severity::Warning,
                _ => Severity::Information,
            },
        };
        let path = found.path().map(Cow::into_owned);
        let value = found.value.as_deref().map(|value| self.decoder.term(value));
        Ok(Finding {
            kind: FindingKind::Shape(constraint),
            message: messages
                .first()
                .map(|message| message.lexical().to_owned())
                .unwrap_or_default(),
            details: FindingDetails::Shape(Box::new(ShapeDetails {
                shape: self.decoder.named(shape.id().clone())?,
                severity: found.severity().clone(),
                messages,
                times: found.times(),
            })),
            focus: self.decoder.term(&found.focus)?,
            path,
            value: value.transpose()?,
            contradicts: None,
            statement: None,
            graph: self.graph_name(found.graph.as_deref())?,
        })
    }
    /// That the input has shapes which nothing was checked against, or rules that did not run.
    pub(super) fn unused(&self, unused: Unused) -> io::Result<Finding> {
        const SHAPE: &str = "http://www.w3.org/ns/shacl#Shape";
        let (kind, all, what, refusal) = match unused {
            Unused::Shapes(refusal) => (FindingKind::UnusedShapes, SHAPE, "shape", refusal),
            Unused::Rules(refusal) => (FindingKind::UnusedRules, Self::RULE, "SHACL rule", refusal),
        };
        let (focus, path) = match &refusal {
            ShapesRefusal::Shape(error) => {
                let property = ShaclPath::Predicate(error.property().clone());
                (error.shape().id().clone(), Some(property))
            }
            // It is about all of them.
            _ => {
                let all: Iri<String> = Iri::parse(all).map_err(io::Error::other)?.into();
                (Term::Iri(all), None)
            }
        };
        Ok(Finding {
            kind,
            message: format!("No {what} of the input was used: {refusal}."),
            details: FindingDetails::UnusedShapes(refusal),
            focus,
            path,
            value: None,
            contradicts: None,
            statement: None,
            graph: GraphName::Default,
        })
    }
    fn ignored(&self, ignored: &Ignored) -> io::Result<Finding> {
        let path = ignored.missing().cloned().map(ShaclPath::Predicate);
        Ok(Finding {
            kind: FindingKind::WithoutEffect,
            message: ignored.message(),
            details: FindingDetails::IgnoredComponent {
                component: ignored.component.clone(),
            },
            focus: self.decoder.named(ignored.shape.clone())?,
            path,
            value: Some(Term::Iri(ignored.component.clone())),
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
            path: Some(ShaclPath::Predicate(property)),
            value: Some(self.decoder.term(&links.object)?),
            contradicts: None,
            statement: None,
            graph: self.graph_name(links.graph.as_deref())?,
        })
    }
}
