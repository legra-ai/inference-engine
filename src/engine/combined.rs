//! Tells people that a run made names equal for a reason other than `owl:sameAs`.
use super::Short;
use std::{cmp::Reverse, fmt};

/// Why names are equal. It never has the value that they share.
#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum CombinedBy {
    /// A functional or inverse functional property.
    Property(String),
    /// A property of which a restriction allows one value.
    OneValue(String),
    /// The properties of a key: the first ones, and how many others there are.
    // bounded: `CombinedBy::ALL` properties.
    Key(Vec<String>, u64),
}
impl CombinedBy {
    /// A key with no more properties is shown as a whole.
    const ALL: usize = 32;
    /// So many properties of a longer key are shown.
    const FIRST: usize = 5;

    /// How many properties of a key are shown, of so many.
    pub const fn shown(properties: usize) -> usize {
        if properties > Self::ALL {
            Self::FIRST
        } else {
            properties
        }
    }
}
impl fmt::Display for CombinedBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Property(property) => {
                write!(f, "the property {}", Short(property))
            }
            Self::OneValue(property) => {
                write!(f, "a restriction to one value of {}", Short(property))
            }
            Self::Key(properties, others) => {
                write!(f, "the key ")?;
                for (place, property) in properties.iter().enumerate() {
                    let comma = if place == 0 { "" } else { ", " };
                    write!(f, "{comma}{}", Short(property))?;
                }
                match others {
                    0 => Ok(()),
                    1 => write!(f, " and 1 more property"),
                    many => write!(f, " and {many} more properties"),
                }
            }
        }
    }
}
/// How many names were made equal to another for one reason.
#[derive(Debug)]
pub(crate) struct CombinedNames {
    pub by: CombinedBy,
    pub names: u64,
}
/// The names that functional and inverse functional properties, restrictions to one value
/// and keys made equal.
///
/// It is information and not a finding: the facts do not contradict each other. It
/// names the properties only, because a shared value, such as a mailbox, can be personal.
#[derive(Debug, Default)]
pub(crate) struct Combined {
    /// Those with the most names first.
    // bounded: `LISTED`.
    reasons: Vec<CombinedNames>,
    /// How many further reasons there are.
    others: u64,
}
impl Combined {
    /// How many reasons are named.
    pub const LISTED: usize = 5;
    const GUIDE: &str =
        "https://legra-ai.github.io/inference-engine/equal-terms/#names-that-were-combined";

    /// Those with the most names stay, whatever the order in which they come.
    pub fn add(&mut self, reason: CombinedNames) {
        fn order(reason: &CombinedNames) -> (Reverse<u64>, &CombinedBy) {
            (Reverse(reason.names), &reason.by)
        }
        let place = self
            .reasons
            .partition_point(|known| order(known) <= order(&reason));
        self.reasons.insert(place, reason);
        if self.reasons.len() > Self::LISTED {
            self.reasons.pop();
            self.others += 1;
        }
    }
    /// Count reasons that are not listed.
    pub const fn add_others(&mut self, others: u64) {
        self.others += others;
    }
}
/// The lines of the notice. Nothing if there are no such names.
impl fmt::Display for Combined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for CombinedNames { by, names } in &self.reasons {
            let noun = if *names == 1 { "name" } else { "names" };
            writeln!(f, "{names} {noun} combined because of {by}")?;
        }
        if self.others > 0 {
            let causes = match self.others {
                1 => "1 more property, restriction or key".to_owned(),
                many => format!("{many} more properties, restrictions or keys"),
            };
            writeln!(f, "  and names combined because of {causes}")?;
        }
        if !self.reasons.is_empty() {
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
