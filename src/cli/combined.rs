//! Tells people that a run made names equal because of a property.
use super::printer::Printer;
use std::fmt;

/// How many names one property made equal to another.
#[derive(Debug)]
pub(super) struct CombinedNames {
    pub property: String,
    pub names: u64,
}
/// The names that functional and inverse functional properties made equal.
///
/// It is information and not a finding: the facts do not contradict each other. It
/// names the properties only, because a shared value, such as a mailbox, can be personal.
#[derive(Debug)]
pub(super) struct Combined {
    /// Those with the most names first.
    // bounded: `LISTED`.
    pub properties: Vec<CombinedNames>,
    /// How many further properties there are.
    pub others: u64,
}
impl Combined {
    /// How many properties are named.
    pub const LISTED: usize = 5;
    const GUIDE: &str =
        "https://legra-ai.github.io/inference-engine/equal-terms/#names-that-were-combined";
}
/// The lines of the notice. Nothing if there are no such names.
impl fmt::Display for Combined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for CombinedNames { property, names } in &self.properties {
            let property = Printer::shortened(property);
            writeln!(
                f,
                "{names} names combined because of the property {property}"
            )?;
        }
        if self.others > 0 {
            writeln!(
                f,
                "  and names combined because of {} more properties",
                self.others
            )?;
        }
        if !self.properties.is_empty() {
            writeln!(
                f,
                "  if they are not the same, see {}\n  \
                 to keep all names apart, use --rules without owl-equality",
                Self::GUIDE
            )?;
        }
        Ok(())
    }
}
