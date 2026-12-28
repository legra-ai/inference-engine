use super::{RuleSet, RuleSource};
use crate::sparql_syntax::{BlankNode, BlankNodeLabel};

impl RuleSet {
    /// The rules, data and imports of several texts as one rule set, as if one of them
    /// imported the others. Messages about a rule then say in which text it is.
    ///
    /// A blank node of a `DATA` block belongs to its own text. The same label in two texts
    /// names two blank nodes.
    #[must_use]
    pub fn union(sets: impl IntoIterator<Item = (RuleSource, Self)>) -> Self {
        let mut union = Self::default();
        for (number, (source, mut set)) in sets.into_iter().enumerate() {
            for rule in &mut set.rules {
                rule.source = Some(source.clone());
            }
            for triple in set.data.iter_mut().flat_map(|block| &mut block.triples) {
                triple.rename_blank_nodes(&mut |node| *node = node.of_text(number));
            }
            union.versions.append(&mut set.versions);
            union.imports.append(&mut set.imports);
            union.data.append(&mut set.data);
            union.rules.append(&mut set.rules);
        }
        union
    }
}
impl BlankNode {
    /// This blank node of one of several texts. A label in a text has no `#`.
    fn of_text(&self, number: usize) -> Self {
        Self::Labelled(BlankNodeLabel::new(match self {
            Self::Labelled(label) => format!("{number}#{}", label.as_str()),
            Self::Anonymous(node) => format!("{number}##{node}"),
            Self::Hidden(node) => format!("{number}#{}{node}", Self::HIDDEN),
        }))
    }
}
