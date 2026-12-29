//! What shapes say about the data, for the caller.
use super::{
    finding::{Finding, FindingDetails, FindingKind, Severity, ShapeDetails, ViolatedConstraint},
    job::{Failure, Task},
};
use crate::engine::{
    Program, ShaclRules, ShapeResult, ShapesApart, ShapesFailure, ShapesOfInput, ShapesRefusal,
    Unfollowed, Validation, store::Handle,
};
use crate::shacl::{Endless, Ignored, Purpose, Unmade, vocabulary as v};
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
    /// What the templates of its rules name in vain.
    // bounded: written out in the shapes graph.
    pub unmade: Vec<Unmade>,
    /// Which of its rules may go on for ever.
    pub endless: Vec<Endless>,
}
impl FoundShapes {
    async fn start(&mut self, rules: ShaclRules, storage: &Handle) -> io::Result<()> {
        self.unmade = rules.unmade().to_vec();
        self.endless = rules.endless().to_vec();
        self.program = Some(rules.start(storage).await?);
        Ok(())
    }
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
                found.start(rules, storage).await?;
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
            Ok(Some(rules)) => found.start(rules, storage).await?,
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
        let source = found.source_constraint()?;
        let source = source.map(|source| self.decoder.term(&source));
        Ok(Finding {
            kind: FindingKind::Shape(constraint),
            message: messages
                .first()
                .map(|message| message.lexical().to_owned())
                .unwrap_or_default(),
            details: FindingDetails::Shape(Box::new(ShapeDetails {
                shape: self.decoder.named(shape.id().clone())?,
                constraint: source.transpose()?,
                severity: found.severity().clone(),
                messages,
                times: found.times(),
            })),
            focus: self.decoder.term(&found.focus)?,
            path,
            value: value.transpose()?,
            contradicts: None,
            statement: None,
            hidden: None,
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
            hidden: None,
            graph: GraphName::Default,
        })
    }
    /// Tell that rules may go on for ever, while the caller can still stop them.
    pub(super) async fn endless(&self, endless: Vec<Endless>) -> Result<(), Failure> {
        for circle in endless {
            // bounded: the rules of the shapes graph.
            let mut rules = Vec::with_capacity(circle.rules.len());
            for rule in circle.rules {
                rules.push(rule.renamed(|id| self.decoder.named(id))?);
            }
            let circle = Endless { rules };
            let message = format!("{}.", circle.message());
            let rules = circle.rules.iter().map(|rule| rule.id().clone());
            let rules: Vec<_> = rules.collect();
            let Some(focus) = rules.first().cloned() else {
                continue;
            };
            self.send(Finding {
                kind: FindingKind::EndlessRules,
                message,
                details: FindingDetails::EndlessRules { rules },
                focus,
                path: None,
                value: None,
                contradicts: None,
                statement: None,
                hidden: None,
                graph: GraphName::Default,
            })
            .await?;
        }
        Ok(())
    }
    /// What the run goes on without.
    pub(super) async fn left_out(
        &self,
        unused: Vec<Unused>,
        unmade: Vec<Unmade>,
    ) -> Result<(), Failure> {
        for unused in unused {
            self.send(self.unused(unused)?).await?;
        }
        for unmade in unmade {
            self.send(self.unmade(unmade)?).await?;
        }
        Ok(())
    }
    /// That a rule has triples which are never made.
    fn unmade(&self, unmade: Unmade) -> io::Result<Finding> {
        let query: Iri<String> = Iri::parse(v::CONSTRUCT).map_err(io::Error::other)?.into();
        let unmade = Unmade {
            rule: unmade.rule.renamed(|id| self.decoder.named(id))?,
            ..unmade
        };
        Ok(Finding {
            kind: FindingKind::WithoutEffect,
            message: format!("{}.", unmade.message()),
            details: FindingDetails::UnboundVariable {
                variable: unmade.variable.name().to_owned(),
            },
            focus: unmade.rule.id().clone(),
            path: Some(ShaclPath::Predicate(query)),
            value: None,
            contradicts: None,
            statement: None,
            hidden: None,
            graph: GraphName::Default,
        })
    }
    fn ignored(&self, ignored: &Ignored) -> io::Result<Finding> {
        let path = ignored.property().cloned().map(ShaclPath::Predicate);
        Ok(Finding {
            kind: FindingKind::WithoutEffect,
            message: ignored.message(),
            details: match ignored.is_property() {
                true => FindingDetails::IgnoredProperty,
                false => FindingDetails::IgnoredComponent {
                    component: ignored.component.clone(),
                },
            },
            focus: self.decoder.named(ignored.shape.clone())?,
            path,
            value: ignored.value().cloned().map(Term::Iri),
            contradicts: None,
            statement: None,
            hidden: None,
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
            hidden: None,
            graph: self.graph_name(links.graph.as_deref())?,
        })
    }
}
