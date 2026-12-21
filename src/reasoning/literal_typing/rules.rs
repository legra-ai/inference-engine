//! The shared rules that type a literal by its datatype.
use crate::reasoning::{
    ReasoningError, ReasoningStore, RuleProgram,
    program::{Rule, Signature},
};
use rdf_reasoning::{Rdf12LiteralRuleId, RdfSelectedDatatype};

/// Which datatype a typing rule is for.
pub(super) trait TypingRuleId: Copy + Eq + Send + Sync {
    fn datatype_iri(self) -> &'static str;
    fn rule(self) -> datalog_structural_model::Rule;
}
impl TypingRuleId for Rdf12LiteralRuleId {
    fn datatype_iri(self) -> &'static str {
        self.datatype().iri()
    }
    fn rule(self) -> datalog_structural_model::Rule {
        self.definition()
    }
}
impl TypingRuleId for RdfSelectedDatatype {
    fn datatype_iri(self) -> &'static str {
        self.iri()
    }
    fn rule(self) -> datalog_structural_model::Rule {
        self.definition()
    }
}

struct TypingRule<I, T> {
    id: I,
    datatype: T,
    rule: Rule<T>,
}
/// The rules for some datatypes, over the terms of one store.
pub(super) struct TypingRules<I, T>(
    // bounded: one per datatype of the finite catalogue.
    Vec<TypingRule<I, T>>,
);
impl<I: TypingRuleId, T: Clone + Eq + Send + Sync> TypingRules<I, T> {
    pub async fn compile<S: ReasoningStore<Term = T>>(
        ids: impl IntoIterator<Item = I>,
        store: &mut S,
    ) -> Result<Self, ReasoningError<S::Error>> {
        // bounded: one per datatype of the finite catalogue.
        let ids: Vec<_> = ids.into_iter().collect();
        let definitions = ids.iter().map(|id| id.rule()).collect();
        let program = RuleProgram::native(definitions, &Signature::LITERALS)?;
        let program = program.resolve(store).await?;
        let mut rules = Vec::with_capacity(ids.len());
        for (id, rule) in ids.into_iter().zip(program.into_rules()) {
            let datatype = store.resolve_iri(id.datatype_iri()).await;
            let datatype = datatype.map_err(ReasoningError::Storage)?;
            rules.push(TypingRule { id, datatype, rule });
        }
        Ok(Self(rules))
    }
    /// The type of a literal that is known to be well-typed.
    pub fn typing(&self, id: I, literal: &T) -> [T; 3] {
        let rule = self.0.iter().find(|rule| rule.id == id);
        let rule = rule.expect("a literal is only validated for a datatype with a rule");
        let metadata = [literal.clone(), rule.datatype.clone()];
        let typing = rule.rule.conclude(&metadata);
        typing.expect("the rule of a datatype applies to its literals")
    }
}
