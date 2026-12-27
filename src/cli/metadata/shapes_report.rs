//! What shapes found, as results of the validation report.
use super::{
    describe::Statements,
    report::Report,
    vocab::{dcterms, issue, sh},
};
use crate::{
    cli::{
        output::Output,
        overturned::RuleOrigin,
        rdf::{Literal, NamedNode},
        store::{EncodedTerm, ReportedOverturned},
    },
    engine::{FindingKind, ShapeResult, ShapesRefusal, Unfollowed},
    shacl::{Ignored, PathNode, PathStatements, Unmade, vocabulary as v},
};
use rdf_structural_model::Term;
use std::io;

impl Report<'_> {
    /// Add a result of a shape. It is there once, however often nested shapes find it.
    pub fn shape(&mut self, output: &mut Output, found: &ShapeResult) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out)?;
        out.state_text(&result, sh::FOCUS_NODE, &found.focus)?;
        if let Some(path) = found.path() {
            let written = PathStatements::of(&path);
            let number = self.latest();
            // An input cannot have such a label, as all of its nodes get longer ones.
            let shown = |node: &PathNode| match node {
                PathNode::Iri(iri) => format!("<{iri}>"),
                PathNode::Known(iri) => format!("<{iri}>"),
                PathNode::Blank(place) => format!("_:result{number}_path{place}"),
            };
            out.state_text(&result, sh::RESULT_PATH, &shown(&written.path))?;
            for (node, property, value) in &written.statements {
                let node = shown(&PathNode::Blank(*node));
                out.state_about(&node, NamedNode::known(property), &shown(value))?;
            }
        }
        if let Some(value) = &found.value {
            out.state_text(&result, sh::VALUE, value)?;
        }
        let severity = NamedNode::trusted(found.severity().as_iri().to_owned());
        out.state(&result, sh::RESULT_SEVERITY, severity)?;
        let component = NamedNode::trusted(found.component().to_owned());
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, component)?;
        out.state_text(&result, sh::SOURCE_SHAPE, &found.source()?)?;
        if let Some(source) = found.source_constraint()? {
            out.state_text(&result, sh::SOURCE_CONSTRAINT, &source)?;
        }
        for message in found.messages() {
            let message = EncodedTerm::text_of(&Term::Literal(message))?;
            out.state_text(&result, sh::RESULT_MESSAGE, &message)?;
        }
        if let Some(graph) = &found.graph {
            out.state_text(&result, dcterms::SOURCE, graph)?;
        }
        Ok(())
    }
    /// Warn that shapes or rules of the input were not used. `what` is one of them.
    pub fn refused(
        &mut self,
        output: &mut Output,
        what: &str,
        refusal: &ShapesRefusal,
    ) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out)?;
        if let Some([shape, property]) = refusal.place()? {
            out.state_text(&result, sh::FOCUS_NODE, &shape)?;
            out.state_text(&result, sh::RESULT_PATH, &property)?;
        } else {
            out.state(&result, sh::FOCUS_NODE, self.node().clone())?;
        }
        out.state(&result, sh::RESULT_SEVERITY, sh::WARNING)?;
        let kind = issue::STATEMENT_WITHOUT_EFFECT;
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        let message = format!("No {what} of the input was used: {refusal}.");
        out.state(&result, sh::RESULT_MESSAGE, Literal::string(message))
    }
    /// Add a graph that has no conclusions of the user's rules, as one of these can be wrong.
    pub fn overturned(
        &mut self,
        output: &mut Output,
        found: &ReportedOverturned,
        origin: &RuleOrigin,
    ) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out)?;
        if let Some([subject, property, object]) = found.facts.first() {
            out.state_text(&result, sh::FOCUS_NODE, subject)?;
            out.state_text(&result, sh::RESULT_PATH, property)?;
            out.state_text(&result, sh::VALUE, object)?;
        } else {
            out.state(&result, sh::FOCUS_NODE, self.node().clone())?;
        }
        out.state(&result, sh::RESULT_SEVERITY, sh::VIOLATION)?;
        let kind = NamedNode::known(FindingKind::OVERTURNED_RULE);
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        if let Some(rule) = origin.node(found.rule) {
            out.state_text(&result, sh::SOURCE_CONSTRAINT, &EncodedTerm::text_of(rule)?)?;
        }
        let message = Literal::string(origin.message(found));
        out.state(&result, sh::RESULT_MESSAGE, message)?;
        if let Some(graph) = &found.graph {
            out.state_text(&result, dcterms::SOURCE, graph)?;
        }
        Ok(())
    }
    /// Add a constraint component that has no effect for a shape.
    pub fn ignored(&mut self, output: &mut Output, ignored: &Ignored) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out)?;
        let shape = EncodedTerm::text_of(&ignored.shape)?;
        out.state_text(&result, sh::FOCUS_NODE, &shape)?;
        if let Some(parameter) = ignored.missing() {
            out.state_text(&result, sh::RESULT_PATH, &format!("<{parameter}>"))?;
        }
        out.state_text(&result, sh::VALUE, &format!("<{}>", ignored.component))?;
        out.state(&result, sh::RESULT_SEVERITY, sh::INFO)?;
        let kind = issue::STATEMENT_WITHOUT_EFFECT;
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        let message = Literal::string(ignored.message());
        out.state(&result, sh::RESULT_MESSAGE, message)
    }
    /// Add a variable that the template of a rule names in vain.
    pub fn unmade(&mut self, output: &mut Output, unmade: &Unmade) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out)?;
        let rule = EncodedTerm::text_of(unmade.rule.id())?;
        out.state_text(&result, sh::FOCUS_NODE, &rule)?;
        let query = NamedNode::known(v::CONSTRUCT);
        out.state(&result, sh::RESULT_PATH, query)?;
        out.state(&result, sh::RESULT_SEVERITY, sh::INFO)?;
        let kind = issue::STATEMENT_WITHOUT_EFFECT;
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        let message = Literal::string(unmade.message());
        out.state(&result, sh::RESULT_MESSAGE, message)
    }
    /// Add links to shapes that were not loaded.
    pub fn unfollowed(&mut self, output: &mut Output, links: &Unfollowed) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out)?;
        out.state_text(&result, sh::FOCUS_NODE, &links.subject)?;
        out.state(&result, sh::RESULT_PATH, NamedNode::known(links.property))?;
        out.state_text(&result, sh::VALUE, &links.object)?;
        out.state(&result, sh::RESULT_SEVERITY, sh::INFO)?;
        let kind = issue::STATEMENT_WITHOUT_EFFECT;
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        out.state(
            &result,
            sh::RESULT_MESSAGE,
            Literal::string(links.message()),
        )?;
        if let Some(graph) = &links.graph {
            out.state_text(&result, dcterms::SOURCE, graph)?;
        }
        Ok(())
    }
}
