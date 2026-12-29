//! Rules that later facts made wrong, for the caller.
use super::{
    error::OverturnedRule,
    finding::{Finding, FindingDetails, FindingKind},
    job::Task,
};
use crate::{
    engine::{
        RuleNames,
        id::{GraphId, Id},
    },
    reasoning::OverturnedNegation,
};
use rdf_structural_model::Term;
use shacl_structural_model::ShaclPath;
use std::io;

impl Task {
    /// That a graph has no conclusions of the rules of the caller.
    pub(super) async fn overturned(
        &self,
        names: &RuleNames,
        graph: GraphId,
        negation: &OverturnedNegation<Id>,
    ) -> io::Result<Finding> {
        // bounded: the patterns of one `NOT` or `GROUP`.
        let mut facts = Vec::new();
        for fact in negation.facts.iter() {
            let [s, p, o] = *fact;
            facts.push([
                self.term(s).await?,
                self.term(p).await?,
                self.term(o).await?,
            ]);
        }
        let shape_rule = names.get(negation.rule).cloned();
        let shape_rule = shape_rule.map(|rule| rule.renamed(|id| self.decoder.named(id)));
        let labels = self.labels.as_ref();
        let rule = OverturnedRule {
            rule: labels.and_then(|rules| rules.rule(negation.rule)).cloned(),
            shape_rule: shape_rule.transpose()?,
            part: negation.part,
            facts,
        };
        let name = match graph.name() {
            Some(name) => Some(self.storage.text(name).await?),
            None => None,
        };
        let (focus, path, value) = match rule.facts.first().cloned() {
            Some([subject, Term::Iri(property), object]) => {
                (subject, Some(ShaclPath::Predicate(property)), Some(object))
            }
            Some([subject, ..]) => (subject, None, None),
            None => (self.decoder.term(&format!("<{}>", Self::RULE))?, None, None),
        };
        Ok(Finding {
            kind: FindingKind::OverturnedRule,
            message: rule.sentence(),
            focus,
            path,
            value,
            contradicts: rule.shape_rule.as_ref().map(|rule| rule.id().clone()),
            statement: None,
            hidden: None,
            graph: self.graph_name(name.as_deref())?,
            details: FindingDetails::OverturnedRule(Box::new(rule)),
        })
    }
}
