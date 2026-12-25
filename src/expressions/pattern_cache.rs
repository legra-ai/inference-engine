use super::{Expression, Function};
use crate::shacl::pattern::{PatternError, TextPattern};
use std::collections::HashMap;

/// Regular expressions that were used lately. Rules mostly have one that never changes.
#[derive(Default)]
pub(super) struct PatternCache {
    // bounded: `MOST` entries.
    known: HashMap<[Box<str>; 2], Option<TextPattern>>,
}
impl PatternCache {
    const MOST: usize = 64;

    /// `None` if it is not valid.
    pub fn get(&mut self, pattern: &str, flags: &str) -> Option<&TextPattern> {
        let key = [pattern.into(), flags.into()];
        if self.known.len() == Self::MOST && !self.known.contains_key(&key) {
            self.known.clear();
        }
        let compile = || TextPattern::capturing(pattern, flags).ok();
        self.known.entry(key).or_insert_with(compile).as_ref()
    }
}
impl<T> Expression<T> {
    /// Check the regular expressions that never change. `text` gives an operand that is the
    /// same `xsd:string` in each solution.
    ///
    /// # Errors
    /// The first one that is not valid.
    pub fn check_patterns<'a>(
        &'a self,
        text: &impl Fn(&'a T) -> Option<&'a str>,
    ) -> Result<(), PatternError> {
        let constant = |argument: Option<&'a Self>| match argument {
            Some(Self::Operand(operand)) => text(operand),
            _ => None,
        };
        let mut parts = Vec::new();
        self.visit_parts(&mut |part| parts.push(part));
        for part in parts {
            let Self::Call(function @ (Function::Regex | Function::Replace), arguments) = part
            else {
                continue;
            };
            let flags = arguments.get(if *function == Function::Regex { 2 } else { 3 });
            let flags = if flags.is_none() {
                Some("")
            } else {
                constant(flags)
            };
            if let (Some(pattern), Some(flags)) = (constant(arguments.get(1)), flags) {
                TextPattern::capturing(pattern, flags)?;
            }
        }
        Ok(())
    }
}
