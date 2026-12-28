use super::{
    InvalidPattern, PatternProblem,
    letters::Letters,
    translate::{Escape, Translation},
};

/// How deep subtractions can be nested.
const MAXIMUM_DEPTH: usize = 32;

impl Translation<'_> {
    /// The class whose `[` was just read, in the syntax of the `regex-automata` crate.
    pub(super) fn class(&mut self, depth: usize) -> Result<String, InvalidPattern> {
        if depth == MAXIMUM_DEPTH {
            return Err(self.source.error_before(PatternProblem::TooDeep));
        }
        let negated = self.source.take('^');
        let mut members = String::new();
        let subtracted = loop {
            let next = self.source.next()?;
            match next {
                ']' if members.is_empty() => {
                    return Err(self.source.error_before(PatternProblem::EmptyClass));
                }
                ']' => break None,
                '-' if self.source.peek() == Some('[') && !members.is_empty() => {
                    self.source.next()?;
                    let subtracted = self.class(depth + 1)?;
                    if self.source.next()? != ']' {
                        return Err(self.source.error_before(PatternProblem::ClassInClass));
                    }
                    break Some(subtracted);
                }
                character => self.member(character, &mut members)?,
            }
        };
        let not = if negated { "^" } else { "" };
        // The negation applies before the subtraction.
        Ok(subtracted.map_or_else(
            || format!("[{not}{members}]"),
            |subtracted| format!("[[{not}{members}]--{subtracted}]"),
        ))
    }
    /// One character, one range or one set, of which the first character was read.
    fn member(&mut self, sign: char, members: &mut String) -> Result<(), InvalidPattern> {
        let first = match self.single(sign)? {
            Escape::One(character) => character,
            Escape::Set(set) => {
                members.push_str(&set);
                return Ok(());
            }
        };
        let mut last = first;
        // XML Schema 1.1, G.4.1: before the end or a subtraction, a hyphen is a character or
        // starts the subtraction. Everywhere else after a character it makes a range.
        if self.source.peek() == Some('-') && !self.hyphen_is_no_range() {
            self.source.next()?;
            let end = self.source.next()?;
            last = match self.single(end)? {
                Escape::One(last) if sign != '-' && end != '-' && first <= last => last,
                _ => return Err(self.source.error_before(PatternProblem::Range)),
            };
        }
        self.letters.write(members, first, last);
        Ok(())
    }
    fn hyphen_is_no_range(&self) -> bool {
        match self.source.ahead(1) {
            None | Some('[' | ']') => true,
            Some('-') => self.source.ahead(2) == Some('['),
            Some(_) => false,
        }
    }
    fn single(&mut self, character: char) -> Result<Escape, InvalidPattern> {
        match character {
            '\\' => self.escape(),
            '[' => Err(self.source.error_before(PatternProblem::ClassInClass)),
            character => Ok(Escape::One(character)),
        }
    }
    /// A class with one character and what the flag `i` adds to it.
    pub(super) fn character(&mut self, character: char) {
        self.output.push('[');
        self.letters.write(&mut self.output, character, character);
        self.output.push(']');
    }
    pub(super) fn block(name: &str) -> Option<String> {
        let mut found = super::blocks::Block::named(name).peekable();
        found.peek()?;
        let mut set = String::from("[");
        for block in found {
            // The blocks of surrogates have no characters.
            if let (Some(first), Some(last)) =
                (char::from_u32(block.first), char::from_u32(block.last))
            {
                Letters::range(&mut set, first, last);
            }
        }
        if set.len() == 1 {
            return Some(super::names::NOTHING.to_owned());
        }
        set.push(']');
        Some(set)
    }
}
