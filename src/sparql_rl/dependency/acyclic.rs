use super::overlap::{Node, Overlap, Side, TooManyComparisons};
use crate::sparql_syntax::TriplePattern;
use std::collections::HashMap;
use std::ptr;

/// A term cannot contain itself, so values that would need this do not exist.
pub(super) struct Acyclic<'a> {
    /// Triple terms on the way from the start to here, with the parts still to visit.
    // bounded: triple terms of one pattern and one template.
    path: Vec<(&'a TriplePattern, Vec<Node<'a>>)>,
    /// Triple terms seen so far, and whether all their parts are visited.
    // bounded: triple terms of one pattern and one template.
    visited: HashMap<*const TriplePattern, bool>,
}
impl<'a> Acyclic<'a> {
    /// Check the triple that a pattern and a template have in common. Every variable
    /// with a value occurs in it.
    pub fn check(
        overlap: &mut Overlap<'a, '_>,
        pattern: &'a TriplePattern,
    ) -> Result<bool, TooManyComparisons> {
        let mut check = Self {
            path: Vec::new(),
            visited: HashMap::new(),
        };
        check.enter(Side::Pattern, pattern);
        while let Some((triple, parts)) = check.path.last_mut() {
            let Some(part) = parts.pop() else {
                check.visited.insert(ptr::from_ref(*triple), true);
                check.path.pop();
                continue;
            };
            if let Node::Triple(side, inner) = overlap.resolve(part)? {
                match check.visited.get(&ptr::from_ref(inner)) {
                    None => check.enter(side, inner),
                    Some(true) => {}
                    Some(false) => return Ok(false),
                }
            }
        }
        Ok(true)
    }
    fn enter(&mut self, side: Side, triple: &'a TriplePattern) {
        self.visited.insert(ptr::from_ref(triple), false);
        // A predicate is no triple term.
        let parts = [&triple.subject, &triple.object].map(|term| Node::term(side, term));
        self.path.push((triple, parts.to_vec()));
    }
}
