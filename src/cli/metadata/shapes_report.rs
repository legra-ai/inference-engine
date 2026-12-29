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
    shacl::{Endless, Ignored, PathNode, PathStatements, Unmade, vocabulary as v},
};
use rdf_structural_model::Term;
use shacl_structural_model::Severity;
use std::io;

impl Report<'_> {
    /// Add a result of a shape. SHACL can count it more often: see [`ShapeResult::times`].
    pub fn shape(&mut self, output: &mut Output, found: &ShapeResult) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let result = self.add(out, found.severity())?;
        self.about(out, &result, found)?;
        for message in found.messages() {
            let message = EncodedTerm::text_of(&Term::Literal(message))?;
            out.state_text(&result, sh::RESULT_MESSAGE, &message)?;
        }
        Ok(())
    }
    /// Note that SHACL counts a result more often than the report has it.
    pub fn repeated(
        &mut self,
        output: &mut Output,
        found: &ShapeResult,
        message: String,
    ) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let note = self.untyped_note(out, message)?;
        self.about(out, &note, found)
    }
    /// What a result and a note about it have in common.
    fn about(
        &self,
        out: &mut Statements<'_, '_>,
        result: &NamedNode,
        found: &ShapeResult,
    ) -> io::Result<()> {
        out.state_text(result, sh::FOCUS_NODE, &found.focus)?;
        if let Some(path) = found.path() {
            let written = PathStatements::of(&path);
            let number = self.latest();
            // An input cannot have such a label, as all of its nodes get longer ones.
            let shown = |node: &PathNode| match node {
                PathNode::Iri(iri) => format!("<{iri}>"),
                PathNode::Known(iri) => format!("<{iri}>"),
                PathNode::Blank(place) => format!("_:result{number}_path{place}"),
            };
            out.state_text(result, sh::RESULT_PATH, &shown(&written.path))?;
            for (node, property, value) in &written.statements {
                let node = shown(&PathNode::Blank(*node));
                out.state_about(&node, NamedNode::known(property), &shown(value))?;
            }
        }
        if let Some(value) = &found.value {
            out.state_text(result, sh::VALUE, value)?;
        }
        let component = NamedNode::trusted(found.component().to_owned());
        out.state(result, sh::SOURCE_CONSTRAINT_COMPONENT, component)?;
        out.state_text(result, sh::SOURCE_SHAPE, &found.source()?)?;
        if let Some(source) = found.source_constraint()? {
            out.state_text(result, sh::SOURCE_CONSTRAINT, &source)?;
        }
        if let Some(graph) = &found.graph {
            out.state_text(result, dcterms::SOURCE, graph)?;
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
        let result = self.add(out, &Severity::Warning)?;
        if let Some([shape, property]) = refusal.place()? {
            out.state_text(&result, sh::FOCUS_NODE, &shape)?;
            out.state_text(&result, sh::RESULT_PATH, &property)?;
        } else {
            out.state(&result, sh::FOCUS_NODE, self.node().clone())?;
        }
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
        let result = self.add(out, &Severity::Violation)?;
        if let Some([subject, property, object]) = found.facts.first() {
            out.state_text(&result, sh::FOCUS_NODE, subject)?;
            out.state_text(&result, sh::RESULT_PATH, property)?;
            out.state_text(&result, sh::VALUE, object)?;
        } else {
            out.state(&result, sh::FOCUS_NODE, self.node().clone())?;
        }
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
    /// Add a constraint component, or a property, that has no effect for a shape.
    pub fn ignored(&mut self, output: &mut Output, ignored: &Ignored) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let note = self.note(out, ignored.message())?;
        let shape = EncodedTerm::text_of(&ignored.shape)?;
        out.state_text(&note, sh::FOCUS_NODE, &shape)?;
        if let Some(parameter) = ignored.property() {
            out.state_text(&note, sh::RESULT_PATH, &format!("<{parameter}>"))?;
        }
        if let Some(value) = ignored.value() {
            out.state_text(&note, sh::VALUE, &format!("<{value}>"))?;
        }
        Ok(())
    }
    /// Add a variable that the template of a rule names in vain.
    pub fn unmade(&mut self, output: &mut Output, unmade: &Unmade) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let note = self.note(out, unmade.message())?;
        let rule = EncodedTerm::text_of(unmade.rule.id())?;
        out.state_text(&note, sh::FOCUS_NODE, &rule)?;
        let query = NamedNode::known(v::CONSTRUCT);
        out.state(&note, sh::RESULT_PATH, query)?;
        Ok(())
    }
    /// Add rules that may go on for ever.
    pub fn endless(&mut self, output: &mut Output, endless: &Endless) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let note = self.untyped_note(out, endless.message())?;
        let kind = NamedNode::known(FindingKind::ENDLESS_RULES);
        out.state(&note, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        // As every note it is about one node. The message names them all.
        if let Some(rule) = endless.rules.first() {
            out.state_text(&note, sh::FOCUS_NODE, &EncodedTerm::text_of(rule.id())?)?;
        }
        Ok(())
    }
    /// Add links to shapes that were not loaded.
    pub fn unfollowed(&mut self, output: &mut Output, links: &Unfollowed) -> io::Result<()> {
        let out = &mut Statements::new(self.run(), output);
        let note = self.note(out, links.message())?;
        out.state_text(&note, sh::FOCUS_NODE, &links.subject)?;
        out.state(&note, sh::RESULT_PATH, NamedNode::known(links.property))?;
        out.state_text(&note, sh::VALUE, &links.object)?;
        if let Some(graph) = &links.graph {
            out.state_text(&note, dcterms::SOURCE, graph)?;
        }
        Ok(())
    }
}
