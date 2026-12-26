//! What to say about a `NOT` that a later fact made false, or a `GROUP` that it changed.
use super::{
    id::GraphId,
    rule_files::RuleFiles,
    store::{Handle, ReportedOverturned, Results},
    summary::Summary,
};
use crate::{
    engine::RuleNames,
    reasoning::{OverturnedPart, RuleReference},
    shacl::ShapeName,
    sparql_rl::{ExecutableRuleSet, RuleLabel, RuleSource},
};
use rdf_structural_model::Term;
use std::{io, path::Path};

/// Where the rules of a run are from, besides those that have names.
pub(super) struct RuleOrigin {
    /// The rules of a shapes graph.
    names: RuleNames,
    files: Option<ExecutableRuleSet>,
}
impl RuleOrigin {
    pub fn new(names: RuleNames, files: Option<&RuleFiles>) -> Self {
        let files = files.map(|files| files.executable.clone());
        Self { names, files }
    }
    fn label(&self, rule: RuleReference) -> Option<&RuleLabel> {
        self.files.as_ref()?.rule(rule)
    }
    fn shape_rule(&self, rule: RuleReference) -> Option<&ShapeName> {
        self.names.get(rule)
    }
    /// The node of a rule of a shapes graph.
    pub fn node(&self, rule: RuleReference) -> Option<&Term> {
        self.shape_rule(rule).map(ShapeName::id)
    }
    /// The message in the report. It has the name of a rule file, and not where that is.
    pub fn message(&self, found: &ReportedOverturned) -> String {
        let shape_rule = self.shape_rule(found.rule);
        let rule = match (self.label(found.rule).cloned(), shape_rule) {
            (Some(mut label), _) => {
                label.source = label.source.map(|source| {
                    let path = source.to_string();
                    let name = Path::new(&path).file_name();
                    RuleSource::new(&name.unwrap_or_default().to_string_lossy())
                });
                label.to_string()
            }
            (None, Some(rule)) => rule.to_string(),
            (None, None) => "a rule".to_owned(),
        };
        found
            .part
            .sentence(&rule, shape_rule.is_some(), found.facts.len())
    }
    /// The same for people who read stderr, with the facts and what to do.
    fn explain(&self, found: &ReportedOverturned, summary: &Summary, effect: &str) -> String {
        let shape_rule = self.shape_rule(found.rule);
        let (rule, alone) = match (self.label(found.rule), shape_rule) {
            (Some(label), _) => (label.to_string(), "the rule files alone on that file"),
            (None, Some(rule)) => (
                rule.to_string(),
                "the SHACL rules on that file with --rules none",
            ),
            (None, None) => ("a rule".to_owned(), "it alone on that file"),
        };
        // bounded: the patterns of one `NOT` or `GROUP`.
        let mut facts = String::new();
        for fact in &found.facts {
            facts.push_str("\n ");
            for term in fact {
                facts.push(' ');
                facts.push_str(&summary.shown(term));
            }
        }
        let graph = match &found.graph {
            None => "the default graph".to_owned(),
            Some(name) => format!("graph {}", summary.shown(name)),
        };
        let (part, happened) = match found.part {
            OverturnedPart::Not => (
                "NOT",
                format!(
                    "used a NOT that is no longer true. When the rule ran, nothing matched the \
                     NOT. Later the other rules of --rules led to this:{facts}"
                ),
            ),
            OverturnedPart::Group => (
                "GROUP",
                format!(
                    "used a GROUP that has other solutions now. The other rules of --rules \
                     went on after the rule ran.{}{facts}",
                    match facts.is_empty() {
                        true => "",
                        false => " These facts belong to a group that changed:",
                    }
                ),
            ),
        };
        format!(
            "in {graph}, {rule} {happened}\nSo a conclusion of the rule can be wrong, {effect}. \
             There are two ways to solve this. Run the other rules first, write \
             their result to a file, and run {alone}. Or change the \
             {part}, so that it asks for facts that only your own rules or the input have."
        )
    }
    /// The error of a strict run, which ends at such a rule.
    pub async fn error(
        &self,
        error: anyhow::Error,
        storage: &Handle,
        graph: GraphId,
    ) -> anyhow::Error {
        let Some(negation) = storage.take_overturned() else {
            return error;
        };
        match ReportedOverturned::new(storage, graph, &negation).await {
            Ok(found) => {
                let summary = Summary::new(storage.clone());
                anyhow::Error::msg(self.explain(&found, &summary, "and the run stopped"))
            }
            // Without its facts the first error still says what happened.
            Err(reading) => error.context(reading),
        }
    }
    /// Say in which graphs the rules had no effect. All of them are in the report.
    pub async fn print(&self, results: &Results, summary: &Summary, graphs: u64) -> io::Result<()> {
        let Some(first) = results.overturned().next().await? else {
            return Ok(());
        };
        let rules = match self.shape_rule(first.rule) {
            Some(_) => "SHACL rules",
            None => "rules of your rule files",
        };
        let effect = format!("and the {rules} were not applied to this graph");
        eprintln!(
            "inference-engine: {}",
            self.explain(&first, summary, &effect)
        );
        match graphs {
            1 => {}
            2 => eprintln!("The {rules} were not applied to 1 other graph for such a reason."),
            many => eprintln!(
                "The {rules} were not applied to {} other graphs for such a reason.",
                many - 1
            ),
        }
        Ok(())
    }
}
