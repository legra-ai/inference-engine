use crate::shacl::ShapeName;

/// Rules that can go on for ever to give each other new terms, such as a rule that counts its own
/// results. Often they do, but it can depend on the data and on their filters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Endless {
    /// At least one.
    // bounded: the rules of the shapes graph.
    pub rules: Vec<ShapeName>,
}
impl Endless {
    /// What it means for the run.
    pub fn message(&self) -> String {
        let names: Vec<_> = self.rules.iter().map(ToString::to_string).collect();
        let itself = match self.rules[..] {
            [_] => "itself",
            _ => "each other",
        };
        format!(
            "{} can give {itself} new values again and again, so the run may not end",
            names.join(" and ")
        )
    }
}
