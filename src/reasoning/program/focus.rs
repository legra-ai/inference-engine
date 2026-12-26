//! The node that a rule runs for.
use datalog_structural_model::{Term, VariableSymbol};

/// A rule of a shape runs once for each of its focus nodes. So a term that it makes belongs to
/// the node and to the solution of the rule itself, and not to the way in which the node became
/// one.
#[derive(Clone, Debug)]
pub(crate) struct Focus {
    /// The node, or the variable that has it.
    pub node: Term,
    /// The variable that can have several values for one node.
    pub way: VariableSymbol,
}
