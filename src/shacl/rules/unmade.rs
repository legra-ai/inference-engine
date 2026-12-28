use crate::{shacl::ShapeName, sparql_syntax::Variable};

/// A variable in the template of a rule that nothing in its query gives a value. SPARQL allows it,
/// and it is hardly ever meant.
#[derive(Clone, Debug)]
pub(crate) struct Unmade {
    pub rule: ShapeName,
    pub variable: Variable,
}
impl Unmade {
    /// What it means for the rule.
    pub fn message(&self) -> String {
        let Self { rule, variable } = self;
        format!(
            "{rule}: {variable} is in the template, but no pattern gives it a value, so its \
             triple is never made"
        )
    }
}
