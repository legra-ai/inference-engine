use super::{
    PatternError, PatternProblem,
    translate::{Escape, Translation},
};

/// How deep subtractions can be nested.
const MAXIMUM_DEPTH: usize = 32;

impl Translation<'_> {
    /// The class whose `[` was just read, in the syntax of the `regex` crate.
    pub(super) fn class(&mut self, depth: usize) -> Result<String, PatternError> {
        if depth == MAXIMUM_DEPTH {
            return Err(self.error_before(PatternProblem::TooDeep));
        }
        let start = self.at;
        let negated = self.peek() == Some('^');
        self.at += usize::from(negated);
        let mut members = String::new();
        let subtracted = loop {
            match self.next()? {
                ']' => break None,
                '[' => return Err(self.error_before(PatternProblem::ClassInClass)),
                '-' if self.peek() == Some('[') && !members.is_empty() => {
                    self.at += 1;
                    let subtracted = self.class(depth + 1)?;
                    if self.next()? != ']' {
                        return Err(self.error_before(PatternProblem::ClassInClass));
                    }
                    break Some(subtracted);
                }
                character => self.member(character, &mut members)?,
            }
        };
        if members.is_empty() {
            return Err(PatternError::new(PatternProblem::EmptyClass, start));
        }
        let not = if negated { "^" } else { "" };
        // The negation applies before the subtraction.
        Ok(subtracted.map_or_else(
            || format!("[{not}{members}]"),
            |subtracted| format!("[[{not}{members}]--{subtracted}]"),
        ))
    }
    /// One character, one range or one set, of which the first character was read.
    fn member(&mut self, first: char, members: &mut String) -> Result<(), PatternError> {
        let first = match self.single(first)? {
            Escape::One(character) => character,
            Escape::Set(set) => {
                members.push_str(&set);
                return Ok(());
            }
        };
        Self::literal(members, first);
        // A `-` before the end or before a subtraction is no range.
        let after = self.input.get(self.at + 1).copied();
        if self.peek() != Some('-') || matches!(after, None | Some(']' | '[')) {
            return Ok(());
        }
        self.at += 1;
        let last = self.next()?;
        members.push('-');
        match self.single(last)? {
            Escape::One(last) => Self::literal(members, last),
            // `[a-\d]` is the character, a hyphen and the set.
            Escape::Set(set) => {
                members.pop();
                Self::literal(members, '-');
                members.push_str(&set);
            }
        }
        Ok(())
    }
    fn single(&mut self, character: char) -> Result<Escape, PatternError> {
        if character == '\\' {
            self.escape()
        } else {
            Ok(Escape::One(character))
        }
    }
}
