//! Whether a part of a query says once more what is before it.
use super::{Part, PartKind};
use crate::sparql_syntax::BlankNode;

/// Parts without what differs if a text repeats them: their places, and the names of blank nodes.
#[derive(PartialEq)]
pub(super) struct Shown(Vec<PartKind>);
impl Shown {
    pub fn of(parts: &[Part]) -> Self {
        let mut shown = Self(Vec::new());
        let mut nodes = Vec::new();
        shown.add(parts, &mut nodes);
        shown
    }
    fn add(&mut self, parts: &[Part], nodes: &mut Vec<BlankNode>) {
        for part in parts {
            match &part.kind {
                PartKind::Nested(inner) => self.add(&inner.parts, nodes),
                PartKind::Triple(triple) => {
                    let mut triple = triple.clone();
                    triple.rename_blank_nodes(&mut |node| Self::number(node, nodes));
                    self.0.push(PartKind::Triple(triple));
                }
                PartKind::Path(path) => {
                    let mut path = path.clone();
                    path.pattern
                        .rename_blank_nodes(&mut |node| Self::number(node, nodes));
                    self.0.push(PartKind::Path(path));
                }
                other => self.0.push(other.clone()),
            }
        }
    }
    fn number(node: &mut BlankNode, nodes: &mut Vec<BlankNode>) {
        let place = nodes.iter().position(|known| known == node);
        let place = place.unwrap_or_else(|| {
            nodes.push(node.clone());
            nodes.len() - 1
        });
        *node = BlankNode::Anonymous(place);
    }
}
