//! Puts the rule of a relation in the place where other rules read the relation.
use super::OwnRelations;
use datalog_structural_model::{Atom, Literal, Program, Rule, RuleHead, RuleIndex};
use std::borrow::Cow;

/// The rules of a translation, of which none reads a relation of its own as a premise that
/// has to match.
///
/// A translation gives the solutions of the first part of a rule a relation if something
/// inside a `NOT` reads them. It has one rule and the names of the variables there, so the
/// body of that rule can stand where the relation is read. The run then has no rows for it,
/// at the price of matching that part of the rule once more.
pub(super) struct Unfolded<'a> {
    /// The rules, each with its place in the program.
    // bounded: the rules of one finite program.
    rules: Vec<(RuleIndex, Cow<'a, Rule>)>,
}
impl<'a> Unfolded<'a> {
    /// Every rule as it is.
    pub fn unchanged(program: &'a Program) -> Self {
        let rules = program.rules.iter().enumerate();
        Self {
            rules: rules
                .map(|(index, rule)| (RuleIndex::new(index), Cow::Borrowed(rule)))
                .collect(),
        }
    }
    pub fn of(program: &'a Program, relations: &OwnRelations) -> Self {
        let mut unfolded = Self::unchanged(program);
        // bounded: the relations of one finite program.
        let mut read: Vec<Atom> = Vec::new();
        for place in 0..unfolded.rules.len() {
            let is_own = |atom: &Atom| relations.named(atom.predicate.as_str()).is_some();
            // The rule of a relation comes before those that read it, so it is unfolded.
            let mut body = Vec::new();
            let mut is_changed = false;
            for literal in &unfolded.rules[place].1.body {
                let definition = match literal {
                    Literal::Positive(atom) if is_own(atom) => unfolded.definition(atom, place),
                    _ => None,
                };
                let Some((atom, definition)) = definition else {
                    body.push(literal.clone());
                    continue;
                };
                body.extend(definition.iter().cloned());
                read.push(atom.clone());
                is_changed = true;
            }
            if is_changed {
                unfolded.rules[place].1.to_mut().body = body;
            }
        }
        unfolded
            .rules
            .retain(|(_, rule)| !matches!(&rule.head, RuleHead::Atom(head) if read.contains(head)));
        unfolded
    }
    /// The body of the rule before this place that has exactly this atom as its head.
    fn definition(&self, atom: &Atom, place: usize) -> Option<(&Atom, &[Literal])> {
        self.rules[..place].iter().find_map(|(_, rule)| {
            let RuleHead::Atom(head) = &rule.head else {
                return None;
            };
            (head == atom).then_some((head, rule.body.as_slice()))
        })
    }
    pub fn program(&self) -> Program {
        let rules = self.rules.iter();
        Program {
            rules: rules.map(|(_, rule)| rule.clone().into_owned()).collect(),
        }
    }
    /// The place of a rule in the program that this was made from.
    pub fn origin(&self, rule: usize) -> RuleIndex {
        self.rules[rule].0
    }
}
